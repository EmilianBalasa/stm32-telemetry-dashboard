// ==============================================================================
//  Project: PC Telemetry Dashboard
//  Description: Embedded Rust firmware using embassy-rs. Manages async tasks
//  for Bluetooth UART reception, PWM servo control, and OLED I2C updates.
// ==============================================================================

#![no_std]
#![no_main]

use defmt::*;
use embassy_executor::Spawner;
use embassy_stm32::Config;
use embassy_stm32::gpio::{Input, Output, Pull, Level, Speed, OutputType};
use embassy_time::{Duration, Timer};
use {defmt_rtt as _, panic_probe as _};

use embassy_stm32::i2c::{I2c, Config as I2cConfig};
use ssd1306::{prelude::*, Ssd1306};
use embedded_graphics::{
    prelude::*,
    pixelcolor::BinaryColor,
    text::{Text, Baseline},
    mono_font::{ascii::FONT_6X10, MonoTextStyleBuilder},
    primitives::{PrimitiveStyle, Rectangle},
};
use core::fmt::Write;
use heapless::String;
use core::sync::atomic::{AtomicU8, Ordering};

use embassy_stm32::timer::simple_pwm::{SimplePwm, PwmPin};
use embassy_stm32::timer::Channel;
use embassy_stm32::time::Hertz;
use embedded_hal::Pwm;

use embassy_stm32::usart::{Uart, Config as UartConfig};
use embassy_stm32::bind_interrupts;

use embassy_stm32::spi::{Spi, Config as SpiConfig};
use smart_leds::{SmartLedsWrite, RGB8};
use ws2812_spi::Ws2812;

bind_interrupts!(struct Irqs {
    UART4 => embassy_stm32::usart::InterruptHandler<embassy_stm32::peripherals::UART4>;
    GPDMA1_CHANNEL0 => embassy_stm32::dma::InterruptHandler<embassy_stm32::peripherals::GPDMA1_CH0>;
    GPDMA1_CHANNEL1 => embassy_stm32::dma::InterruptHandler<embassy_stm32::peripherals::GPDMA1_CH1>;
});

static MENU_PAGE: AtomicU8 = AtomicU8::new(0);
static CPU_TEMP: AtomicU8 = AtomicU8::new(0);
static GPU_TEMP: AtomicU8 = AtomicU8::new(0);
static NET_DOWN: AtomicU8 = AtomicU8::new(0);
static NET_UP: AtomicU8 = AtomicU8::new(0);
static BUTTON_PRESSED: AtomicU8 = AtomicU8::new(0);

// SERVO
#[embassy_executor::task]
async fn servo_task(mut pwm: SimplePwm<'static, embassy_stm32::peripherals::TIM3>) {
    let max_duty = pwm.get_max_duty() as f32;
    pwm.enable(Channel::Ch1);
    pwm.enable(Channel::Ch4);

    let min_duty = max_duty * 0.025;
    let max_angle_duty = max_duty * 0.125;
    let duty_range = max_angle_duty - min_duty;

    loop {
        let cpu = CPU_TEMP.load(Ordering::Relaxed) as f32;
        let cpu_fraction = cpu.clamp(0.0, 110.0) / 110.0;
        let cpu_duty = max_angle_duty - cpu_fraction * duty_range;
        pwm.set_duty(Channel::Ch1, cpu_duty as u32);

        let gpu = GPU_TEMP.load(Ordering::Relaxed) as f32;
        let gpu_fraction = gpu.clamp(0.0, 110.0) / 110.0;
        let gpu_duty = max_angle_duty - gpu_fraction * duty_range;
        pwm.set_duty(Channel::Ch4, gpu_duty as u32);

        Timer::after(Duration::from_millis(100)).await;
    }
}

// ENCODER
#[embassy_executor::task]
async fn encoder_task(
    clk: Input<'static>,
    dt: Input<'static>,
    btn: Input<'static>,
) {
    let mut last_clk = clk.is_high();
    let mut last_btn = true;

    loop {
        let current_clk = clk.is_high();
        if current_clk != last_clk {
            if !current_clk {
                let current = MENU_PAGE.load(Ordering::Relaxed);
                if dt.is_high() {
                    MENU_PAGE.store(if current == 0 { 1 } else { 0 }, Ordering::Relaxed);
                } else {
                    MENU_PAGE.store(if current == 0 { 1 } else { 0 }, Ordering::Relaxed);
                }
            }
            last_clk = current_clk;
        }

        let current_btn = btn.is_high();
        if last_btn && !current_btn {
            Timer::after(Duration::from_millis(20)).await;
            if !btn.is_high() {
                BUTTON_PRESSED.store(1, Ordering::Relaxed);
            }
        }
        last_btn = current_btn;

        Timer::after(Duration::from_micros(500)).await;
    }
}

// BLUETOOTH
#[embassy_executor::task]
async fn bluetooth_task(mut uart: Uart<'static, embassy_stm32::mode::Async>) {
    let _ = uart.write(b"Dashboard Ready!\n").await;
    
    loop {
        if BUTTON_PRESSED.load(Ordering::Relaxed) == 1 {
            let _ = uart.write(b"BTN\n").await;
            BUTTON_PRESSED.store(0, Ordering::Relaxed);
        }

        let mut buf = [0u8; 128];
        match embassy_time::with_timeout(Duration::from_millis(100), uart.read_until_idle(&mut buf)).await {
            Ok(Ok(len)) => {
                if len > 0 {
                    let s = core::str::from_utf8(&buf[..len]).unwrap_or("");
                    defmt::info!("UART: {}", s);
                    
                    let mut cpu = CPU_TEMP.load(Ordering::Relaxed);
                    let mut gpu = GPU_TEMP.load(Ordering::Relaxed);
                    let mut down = NET_DOWN.load(Ordering::Relaxed);
                    let mut up = NET_UP.load(Ordering::Relaxed);

                    for token in s.split_whitespace() {
                        let mut parts = token.split(':');
                        if let (Some(k), Some(v)) = (parts.next(), parts.next()) {
                            let val: u8 = v.trim().parse().unwrap_or(0);
                            match k {
                                "C" => cpu = val,
                                "G" => gpu = val,
                                "D" => down = val,
                                "U" => up = val,
                                _ => {}
                            }
                        }
                    }
                    CPU_TEMP.store(cpu, Ordering::Relaxed);
                    GPU_TEMP.store(gpu, Ordering::Relaxed);
                    NET_DOWN.store(down, Ordering::Relaxed);
                    NET_UP.store(up, Ordering::Relaxed);
                }
            }
            _ => {}
        }
        Timer::after(Duration::from_millis(10)).await;
    }
}

// MAIN
#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let mut config = Config::default();
    config.rcc.msis = Some(embassy_stm32::rcc::MSIRange::Range48mhz);
    config.rcc.sys = embassy_stm32::rcc::Sysclk::Msis;
    let p = embassy_stm32::init(config);

    // Delay to let the OLED screen power up completely before I2C initialization
    Timer::after(Duration::from_millis(100)).await;

    // OLED I2C1 (SCL: PB6, SDA: PB7)
    let i2c = I2c::new_blocking(p.I2C1, p.PB6, p.PB7, I2cConfig::default());
    let interface = ssd1306::I2CDisplayInterface::new_custom_address(i2c, 0x3C);
    let mut display: Ssd1306<I2CInterface<I2c<'_, embassy_stm32::mode::Blocking, embassy_stm32::i2c::Master>>, DisplaySize128x64, ssd1306::mode::BufferedGraphicsMode<DisplaySize128x64>> = Ssd1306::new(interface, DisplaySize128x64, DisplayRotation::Rotate0).into_buffered_graphics_mode();
    if display.init().is_err() { error!("OLED init failed!"); }
    display.clear(BinaryColor::Off).unwrap();

    let text_style = MonoTextStyleBuilder::new().font(&FONT_6X10).text_color(BinaryColor::On).build();
    let inverse_style = MonoTextStyleBuilder::new().font(&FONT_6X10).text_color(BinaryColor::Off).build();

    // Servos (CPU: PC6, GPU: PC9)
    let ch1 = PwmPin::new(p.PC6, OutputType::PushPull);
    let ch4 = PwmPin::new(p.PC9, OutputType::PushPull);
    let pwm = SimplePwm::new(p.TIM3, Some(ch1), None, None, Some(ch4), Hertz(50), Default::default());
    spawner.spawn(servo_task(pwm).unwrap());

    // Encoder (CLK: PB10, DT: PB3, SW: PB5)
    let clk_pin = Input::new(p.PB10, Pull::Up);
    let dt_pin = Input::new(p.PB3, Pull::Up);
    let btn_pin = Input::new(p.PB5, Pull::Up);
    spawner.spawn(encoder_task(clk_pin, dt_pin, btn_pin).unwrap());

    // Bluetooth UART (TX: PA0, RX: PA1)
    let mut uart_config = UartConfig::default();
    uart_config.baudrate = 9600;
    let uart_bt = Uart::new(p.UART4, p.PA1, p.PA0, p.GPDMA1_CH0, p.GPDMA1_CH1, Irqs, uart_config).unwrap();
    spawner.spawn(bluetooth_task(uart_bt).unwrap());

    // Buzzer (PA6) & Motor (PB4)
    let mut buzzer = Output::new(p.PA6, Level::Low, Speed::Low);
    let mut motor = Output::new(p.PB4, Level::Low, Speed::Low);

    // WS2812 SPI1 (SCK: PA5, MOSI: PA7)
    let mut spi_config = SpiConfig::default();
    spi_config.frequency = Hertz(3_000_000);
    let spi = Spi::new_blocking_txonly(p.SPI1, p.PA5, p.PA7, spi_config);
    let mut ws2812 = Ws2812::new(spi);
    let mut leds = [RGB8::default(); 8];

    let mut flash = false;
    loop {
        display.clear(BinaryColor::Off).unwrap();
        Rectangle::new(Point::new(0, 0), Size::new(128, 12)).into_styled(PrimitiveStyle::with_fill(BinaryColor::On)).draw(&mut display).unwrap();
        
        let page = MENU_PAGE.load(Ordering::Relaxed);
        let cpu = CPU_TEMP.load(Ordering::Relaxed);
        let gpu = GPU_TEMP.load(Ordering::Relaxed);

        if page == 0 {
            Text::with_baseline(" TEMPERATURI PC ", Point::new(20, 1), inverse_style, Baseline::Top).draw(&mut display).unwrap();
            let mut buf_cpu: String<32> = String::new();
            core::write!(&mut buf_cpu, "CPU: {} C", cpu).unwrap();
            Text::with_baseline(&buf_cpu, Point::new(0, 18), text_style, Baseline::Top).draw(&mut display).unwrap();
            
            let mut buf_gpu: String<32> = String::new();
            core::write!(&mut buf_gpu, "GPU: {} C", gpu).unwrap();
            Text::with_baseline(&buf_gpu, Point::new(0, 33), text_style, Baseline::Top).draw(&mut display).unwrap();
        } else {
            Text::with_baseline(" RETEA INTERNET ", Point::new(20, 1), inverse_style, Baseline::Top).draw(&mut display).unwrap();
            let down = NET_DOWN.load(Ordering::Relaxed);
            let up = NET_UP.load(Ordering::Relaxed);
            
            let mut buf_down: String<32> = String::new();
            core::write!(&mut buf_down, "Download: {} MB/s", down).unwrap();
            Text::with_baseline(&buf_down, Point::new(0, 18), text_style, Baseline::Top).draw(&mut display).unwrap();
            
            let mut buf_up: String<32> = String::new();
            core::write!(&mut buf_up, "Upload:   {} MB/s", up).unwrap();
            Text::with_baseline(&buf_up, Point::new(0, 33), text_style, Baseline::Top).draw(&mut display).unwrap();
        }

        let mut color = RGB8::new(0, 10, 0);

        if cpu >= 80 || gpu >= 70 {
            color = RGB8::new(10, 0, 0);
            flash = !flash;
            if flash {
                buzzer.set_high(); motor.set_high();
            } else {
                buzzer.set_low(); motor.set_low();
            }
        } else if cpu >= 60 || gpu >= 60 {
            color = RGB8::new(10, 10, 0);
            buzzer.set_low(); motor.set_low();
        } else {
            buzzer.set_low(); motor.set_low();
        }

        for led in leds.iter_mut() {
            *led = color;
        }
        
        let _ = ws2812.write(leds.iter().cloned());
        let _ = display.flush();
        
        Timer::after(Duration::from_millis(200)).await;
    }
}
