/**
 * Standardized MCU Adapter & PinBus contract for Forma Studio Sim Lab.
 *
 * Phase 1 provides `AvrAtmega328pAdapter` (Arduino Uno/Nano via `avr8js` + `arduino-cli`).
 * Future adapters (`Esp32Adapter`, `Stm32Adapter`, `HilSerialAdapter`) implement the same
 * `McuAdapter` interface so circuit, drivetrain, and 3D physics remain untouched.
 */

export interface PinBusOut {
  digital: Record<string, boolean>;
  pwm_duty: Record<string, number>;
  pwm_freq_hz: Record<string, number>;
  buzzer_hz: number;
  lcd_lines: [string, string];
}

export interface PinBusIn {
  digital: Record<string, boolean>;
  analog_v: Record<string, number>;
  adc_10bit: Record<string, number>;
  ultrasonic_cm: Record<string, number>;
}

export interface McuStepResult {
  pinOut: PinBusOut;
  serialChunk: string;
  cyclesExecuted: number;
}

export interface McuPeripheralConfig {
  ultrasonic?: {
    id: string;
    pinTrig: string;
    pinEcho: string;
  }[];
  buzzerPin?: string;
  lcdI2cAddr?: number;
}

export interface McuAdapter {
  readonly family: string;
  loadHex(hexText: string, peripherals?: McuPeripheralConfig): void;
  step(dtMs: number, input: PinBusIn): McuStepResult;
  reset(): void;
  dispose(): void;
}
