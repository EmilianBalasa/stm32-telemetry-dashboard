[![Review Assignment Due Date](https://classroom.github.com/assets/deadline-readme-button-22041afd0340ce965d47ae6ef1cefeee28c7c493a6346c4f15d667ab976d596c.svg)](https://classroom.github.com/a/sVB0pKHF)

# 🖥️ PC Telemetry Dashboard (STM32 & Rust)

An embedded dashboard for your PC that displays real-time telemetry data (CPU/GPU temperatures and Network speeds) using an STM32 microcontroller and Rust. 

The dashboard features a physical OLED display, servo-controlled gauges, RGB LED alerts, and a rotary encoder to switch between telemetry pages and control PC media volume (mute).

## ✨ Features

- **📊 Real-time Monitoring**: Displays CPU/GPU temperatures and network upload/download speeds.
- **⚙️ Servo Gauges**: Two physical servos act as analog gauges for CPU and GPU temperatures.
- **🌈 RGB LED Status**: WS2812 LEDs indicate system status:
  - 🟢 **Green**: Normal operation.
  - 🟡 **Yellow**: Warning (CPU or GPU > 60°C).
  - 🔴 **Flashing Red**: Critical (CPU > 85°C or GPU > 70°C).
- **🚨 Alarms**: Active buzzer and vibration motor triggers on critical temperatures.
- **📟 OLED Display**: An SSD1306 OLED screen with multiple pages.
- **🎛️ Rotary Encoder**: Switch between "PC Temperatures" and "Internet Network" pages. Pressing the encoder button sends a signal to your PC to toggle the system mute!
- **📶 Wireless Bluetooth Communication**: Uses a Bluetooth serial module (like HC-06) for wireless data transmission between the PC and the dashboard.

## 🛠️ Hardware Requirements

- **Microcontroller**: STM32U545RE (or compatible STM32 board)
- **Display**: SSD1306 OLED (I2C)
- **Actuators**: 2x Servo Motors (PWM)
- **Indicators**: WS2812 RGB LED strip/ring, Buzzer, Vibration Motor
- **Inputs**: Rotary Encoder
- **Communication**: Bluetooth UART Module (e.g., HC-06)

### Pin Configuration

| Hardware Module   | STM32 Nucleo Pins                    | Communication |
|-------------------|--------------------------------------|---------------|
| **OLED Display**  | `PB6` (SCL), `PB7` (SDA)             | I2C1        |
| **Bluetooth**     | `PA0` (TX), `PA1` (RX)               | UART4       |
| **Servos**        | `PC6` (CPU), `PC9` (GPU)             | TIM3 PWM    |
| **WS2812 LEDs**   | `PA5` (SCK), `PA7` (MOSI)            | SPI1        |
| **Encoder**       | `PB10` (CLK), `PB3` (DT), `PB5` (SW) | GPIO Input  |
| **Buzzer**        | `PA6`                                | GPIO Output |
| **Motor**         | `PB4`                                | GPIO Output |

## 🚀 Software Stack

1. **Rust Firmware (`embassy`)**: The microcontroller firmware is written entirely in Rust using the asynchronous `embassy-rs` framework for safe and efficient task scheduling without a full RTOS.
2. **Python Host Script (`host_telemetry.py`)**: A Python script runs in the background on your Windows PC, collecting telemetry data and sending it over Bluetooth Serial.

### Host Script Dependencies (Python)

The script uses multiple libraries to gather hardware data. Make sure to install the requirements:

```bash
pip install pyserial psutil pynput wmi pynvml
```

*Note: The script also attempts to read temperatures via CoreTemp's shared memory if available.*

## 🏃‍♂️ How to Run

### 1. Flash the Firmware (STM32)

Make sure you have Rust and the appropriate targets installed for ARM Cortex-M:

```bash
cargo build --release
cargo run --release
```
*(The project uses `probe-rs` / `defmt` for flashing and logging.)*

### 2. Run the Host Script (Windows)

1. Pair your Bluetooth module (e.g., HC-06) with your PC.
2. Identify the COM port assigned to the Bluetooth module (default is `COM5`).
3. If necessary, update the `BLUETOOTH_COM_PORT` variable inside `host_telemetry.py`.
4. Run the script:

```bash
python host_telemetry.py
```

The script will begin sending data in the format `C:<cpu> G:<gpu> D:<down> U:<up>` to the STM32 dashboard, and wait for commands like `BTN` from the board to mute the PC.

## 🔮 Future Improvements

- **Custom GUI Host Tool:** Replace the console-based Python script with a system-tray application.
- **Dynamic Fan Curve:** Add an additional PWM channel to control a physical PC case fan based on the telemetry data.
- **More OLED Pages:** Implement RAM usage and Disk I/O monitoring menus.

## 📜 License & Credits

Developed for the PM Rust Students Course (Universitatea Politehnica Bucuresti).

### Acknowledgments
Special thanks to the `embassy-rs` community for providing an incredibly robust asynchronous framework for bare-metal ARM microcontrollers.

## 🔧 Troubleshooting

- **Bluetooth connection fails / COM Port Error:** Ensure that the HC-06 module is properly paired in Windows Settings. If the script throws a `SerialException`, verify that the `BLUETOOTH_COM_PORT` variable in `host_telemetry.py` matches the outgoing port assigned by your OS.
- **OLED Screen is blank on boot:** The STM32 boots faster than the SSD1306 display initializes. Press the physical `RESET` button on the STM32 Nucleo board to perform a warm reboot of the microcontroller while keeping the display powered.
