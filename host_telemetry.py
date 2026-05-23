import serial
import time
import psutil
import threading
from pynput.keyboard import Key, Controller

# Change the COM port here to match the HC-06 module in Windows!
BLUETOOTH_COM_PORT = 'COM5' 
BAUD_RATE = 9600

keyboard = Controller()

try:
    import wmi
    w = wmi.WMI(namespace="root\\wmi")
    HAS_WMI = True
except ImportError:
    HAS_WMI = False
    print("Module 'wmi' is not installed. Using Load % instead of CPU temperature.")

try:
    import pynvml
    pynvml.nvmlInit()
    gpu_handle = pynvml.nvmlDeviceGetHandleByIndex(0)
    HAS_NVML = True
except Exception:
    HAS_NVML = False
    print("Module 'pynvml' is not installed or Nvidia GPU not found.")

import mmap
import struct

def get_coretemp():
    try:
        shm = mmap.mmap(0, 4096, "CoreTempMappingObject", mmap.ACCESS_READ)
        
        core_cnt = struct.unpack_from("I", shm, 1536)[0]
        if core_cnt <= 0 or core_cnt > 256:
            shm.close()
            return None
            
        temps = struct.unpack_from(f"{core_cnt}f", shm, 1544)
        shm.close()
        
        avg_temp = sum(temps) / core_cnt
        return int(avg_temp)
    except Exception:
        return None

def get_cpu_temp_or_load():
    global cpu_wmi_failed
    
    ct_temp = get_coretemp()
    if ct_temp is not None and ct_temp > 0:
        return ct_temp

    if HAS_WMI:
        try:
            temperature_info = w.MSAcpi_ThermalZoneTemperature()
            if temperature_info:
                temp_c = (temperature_info[0].CurrentTemperature / 10.0) - 273.15
                return int(temp_c)
        except Exception:
            pass
            
    if not hasattr(get_cpu_temp_or_load, 'warned'):
        print("\n[WARNING] Windows WMI failed, and CoreTemp is not open!")
        print("-> Using CPU Load % instead of temperature.\n")
        get_cpu_temp_or_load.warned = True
        
    return int(psutil.cpu_percent())

def get_gpu_temp_or_load():
    if HAS_NVML:
        try:
            temp = pynvml.nvmlDeviceGetTemperature(gpu_handle, pynvml.NVML_TEMPERATURE_GPU)
            return int(temp)
        except Exception:
            pass
    return 0

last_net_io = psutil.net_io_counters()
last_time = time.time()

def get_network_speeds():
    global last_net_io, last_time
    
    current_net_io = psutil.net_io_counters()
    current_time = time.time()
    
    dt = current_time - last_time
    down_bytes = current_net_io.bytes_recv - last_net_io.bytes_recv
    up_bytes = current_net_io.bytes_sent - last_net_io.bytes_sent
    
    last_net_io = current_net_io
    last_time = current_time
    
    down_mbps = (down_bytes / dt) / (1024 * 1024)
    up_mbps = (up_bytes / dt) / (1024 * 1024)
    
    return int(down_mbps), int(up_mbps)

def read_from_dashboard(ser):
    print("UART reading thread started.")
    while True:
        try:
            if ser.in_waiting > 0:
                line = ser.readline().decode('utf-8').strip()
                if line == "BTN":
                    print("=> Encoder Button Pressed! Sending Mute command to PC.")
                    keyboard.press(Key.media_volume_mute)
                    keyboard.release(Key.media_volume_mute)
                elif line:
                    print(f"STM32: {line}")
        except Exception as e:
            print(f"UART read error: {e}")
            time.sleep(1)
        time.sleep(0.05)

def main():
    print(f"Connecting to {BLUETOOTH_COM_PORT}...")
    try:
        ser = serial.Serial(BLUETOOTH_COM_PORT, BAUD_RATE, timeout=1)
        print("Connected successfully!")
    except Exception as e:
        print(f"Failed to connect to {BLUETOOTH_COM_PORT}. ERROR: {e}")
        return

    t = threading.Thread(target=read_from_dashboard, args=(ser,), daemon=True)
    t.start()

    print("Starting telemetry data transmission (press Ctrl+C to stop)...")
    try:
        while True:
            cpu = get_cpu_temp_or_load()
            gpu = get_gpu_temp_or_load()
            down, up = get_network_speeds()

            data_string = f"C:{cpu} G:{gpu} D:{down} U:{up}\n"
            
            ser.write(data_string.encode('utf-8'))
            print(f"Sent: {data_string.strip()}")
            
            time.sleep(0.5)

    except KeyboardInterrupt:
        print("\nStopped by user.")
    finally:
        ser.close()

if __name__ == "__main__":
    main()
