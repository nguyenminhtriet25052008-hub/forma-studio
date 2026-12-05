/**
 * Cycle-accurate ATmega328P (Arduino Uno/Nano, 16 MHz) MCU runtime built on `avr8js`.
 * Shared by both the Forma Studio Web Worker and headless CLI E2E verification scripts.
 *
 * Supports:
 * - Intel HEX program loading
 * - Digital GPIO (D0-D13, A0-A5) with INPUT_PULLUP respect
 * - Hardware Timer0/1/2 PWM duty readout (OCR0A/B, OCR1A/B, OCR2A/B)
 * - 10-bit ADC voltage injection (A0-A5)
 * - Cycle-accurate HC-SR04 TRIG/ECHO microsecond pulse generator
 * - I2C/TWI PCF8574 + HD44780 LCD 16x2 decoder (default 0x27)
 * - USART0 Serial output + Buzzer toggle-frequency meter
 */

import {
  AVRADC,
  AVREEPROM,
  AVRIOPort,
  AVRTimer,
  AVRTWI,
  AVRUSART,
  CPU,
  EEPROMMemoryBackend,
  PinState,
  TWIEventHandler,
  adcConfig,
  avrInstruction,
  eepromConfig,
  portBConfig,
  portCConfig,
  portDConfig,
  timer0Config,
  timer1Config,
  timer2Config,
  twiConfig,
  usart0Config,
} from "avr8js";
import type { McuAdapter, McuPeripheralConfig, McuStepResult, PinBusIn, PinBusOut } from "./mcuAdapter";

const MHZ16 = 16_000_000;

export function parseIntelHex(hex: string, target: Uint8Array): void {
  target.fill(0);
  for (const rawLine of hex.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line.startsWith(":") || line.length < 11) continue;
    const byteCount = parseInt(line.slice(1, 3), 16);
    const addr = parseInt(line.slice(3, 7), 16);
    const recType = parseInt(line.slice(7, 9), 16);
    if (recType === 0x00) {
      for (let i = 0; i < byteCount; i++) {
        const b = parseInt(line.slice(9 + i * 2, 11 + i * 2), 16);
        if (addr + i < target.length) target[addr + i] = b;
      }
    } else if (recType === 0x01) {
      break;
    }
  }
}

/** Minimal PCF8574 + HD44780 4-bit I2C LCD 16x2 decoder for `LiquidCrystal_I2C`. */
class Lcd1602I2cSlave implements TWIEventHandler {
  private twi: AVRTWI;
  private addr: number;
  private active = false;
  private ddram = new Uint8Array(128).fill(0x20);
  private cursor = 0;
  private highNibble: number | null = null;
  private lastEn = false;
  private is4Bit = false;
  public backlight = true;

  constructor(twi: AVRTWI, addr = 0x27) {
    this.twi = twi;
    this.addr = addr;
  }

  reset() {
    this.ddram.fill(0x20);
    this.cursor = 0;
    this.highNibble = null;
    this.lastEn = false;
    this.is4Bit = false;
  }

  start(): void {
    this.twi.completeStart();
  }

  stop(): void {
    this.active = false;
    this.twi.completeStop();
  }

  connectToSlave(addr: number, _write: boolean): void {
    this.active = addr === this.addr;
    this.twi.completeConnect(this.active);
  }

  readByte(_ack: boolean): void {
    this.twi.completeRead(0xff);
  }

  writeByte(val: number): void {
    if (this.active) {
      // PCF8574 standard backpack mapping: P0=RS, P1=RW, P2=EN, P3=BL, P4..P7=D4..D7
      const rs = (val & 0x01) !== 0;
      const rw = (val & 0x02) !== 0;
      const en = (val & 0x04) !== 0;
      this.backlight = (val & 0x08) !== 0;
      const nibble = (val >> 4) & 0x0f;

      // Latch on falling edge of EN
      if (this.lastEn && !en && !rw) {
        if (!this.is4Bit) {
          if (!rs && nibble === 0x02) {
            this.is4Bit = true;
            this.highNibble = null;
          }
        } else if (this.highNibble === null) {
          this.highNibble = nibble;
        } else {
          const byte = (this.highNibble << 4) | nibble;
          this.highNibble = null;
          this.processByte(rs, byte);
        }
      }
      this.lastEn = en;
    }
    this.twi.completeWrite(this.active);
  }

  private processByte(rs: boolean, byte: number): void {
    if (!rs) {
      if (byte === 0x01) {
        this.ddram.fill(0x20);
        this.cursor = 0;
      } else if ((byte & 0xfe) === 0x02) {
        this.cursor = 0;
      } else if ((byte & 0x80) !== 0) {
        this.cursor = byte & 0x7f;
      }
    } else {
      if (this.cursor < this.ddram.length) {
        this.ddram[this.cursor] = byte >= 32 && byte <= 126 ? byte : 0x20;
      }
      this.cursor = (this.cursor + 1) & 0x7f;
    }
  }

  getLines(): [string, string] {
    const readRow = (offset: number) => {
      let s = "";
      for (let i = 0; i < 16; i++) {
        const ch = this.ddram[offset + i];
        s += String.fromCharCode(ch >= 32 && ch <= 126 ? ch : 32);
      }
      return s;
    };
    return [readRow(0x00), readRow(0x40)];
  }
}

type PortKey = "B" | "C" | "D";

function mapArduinoPin(pin: string): { port: PortKey; bit: number; adc?: number } | null {
  const p = pin.trim().toUpperCase();
  if (p.startsWith("D")) {
    const n = parseInt(p.slice(1), 10);
    if (n >= 0 && n <= 7) return { port: "D", bit: n };
    if (n >= 8 && n <= 13) return { port: "B", bit: n - 8 };
  }
  if (p.startsWith("A")) {
    const n = parseInt(p.slice(1), 10);
    if (n >= 0 && n <= 5) return { port: "C", bit: n, adc: n };
  }
  return null;
}

interface UltrasonicState {
  id: string;
  trig: { port: PortKey; bit: number };
  echo: { port: PortKey; bit: number };
  lastTrigHigh: boolean;
  trigRiseCycle: number;
  echoHighAt: number | null;
  echoLowAt: number | null;
  distanceCm: number;
}

export class AvrAtmega328pAdapter implements McuAdapter {
  readonly family = "avr_atmega328p";
  private progBytes = new Uint8Array(32768);
  private cpu!: CPU;
  private portB!: AVRIOPort;
  private portC!: AVRIOPort;
  private portD!: AVRIOPort;
  private adc!: AVRADC;
  private usart!: AVRUSART;
  private twi!: AVRTWI;
  private lcd!: Lcd1602I2cSlave;
  private serialBuf = "";
  private peripherals: McuPeripheralConfig = {};
  private ultrasonics: UltrasonicState[] = [];
  private buzzerPin: { port: PortKey; bit: number } | null = null;
  private buzzerToggles = 0;
  private lastBuzzerState = false;
  private initialized = false;

  loadHex(hexText: string, peripherals: McuPeripheralConfig = {}): void {
    this.peripherals = peripherals;
    parseIntelHex(hexText, this.progBytes);
    this.rebuildCpu();
  }

  reset(): void {
    if (this.initialized) {
      this.rebuildCpu();
    }
  }

  dispose(): void {
    this.initialized = false;
  }

  private getPort(k: PortKey): AVRIOPort {
    if (k === "B") return this.portB;
    if (k === "C") return this.portC;
    return this.portD;
  }

  private rebuildCpu(): void {
    const prog16 = new Uint16Array(this.progBytes.buffer);
    this.cpu = new CPU(prog16);
    this.portB = new AVRIOPort(this.cpu, portBConfig);
    this.portC = new AVRIOPort(this.cpu, portCConfig);
    this.portD = new AVRIOPort(this.cpu, portDConfig);
    new AVRTimer(this.cpu, timer0Config);
    new AVRTimer(this.cpu, timer1Config);
    new AVRTimer(this.cpu, timer2Config);
    this.adc = new AVRADC(this.cpu, adcConfig);
    this.adc.avcc = 5.0;
    this.adc.aref = 5.0;
    this.usart = new AVRUSART(this.cpu, usart0Config, MHZ16);
    this.twi = new AVRTWI(this.cpu, twiConfig, MHZ16);
    this.lcd = new Lcd1602I2cSlave(this.twi, this.peripherals.lcdI2cAddr ?? 0x27);
    this.twi.eventHandler = this.lcd;
    new AVREEPROM(this.cpu, new EEPROMMemoryBackend(1024), eepromConfig);

    this.serialBuf = "";
    this.usart.onByteTransmit = (b: number) => {
      this.serialBuf += String.fromCharCode(b);
    };

    // Configure ultrasonic peripherals
    this.ultrasonics = [];
    for (const u of this.peripherals.ultrasonic ?? []) {
      const trig = mapArduinoPin(u.pinTrig);
      const echo = mapArduinoPin(u.pinEcho);
      if (trig && echo) {
        const st: UltrasonicState = {
          id: u.id,
          trig: { port: trig.port, bit: trig.bit },
          echo: { port: echo.port, bit: echo.bit },
          lastTrigHigh: false,
          trigRiseCycle: 0,
          echoHighAt: null,
          echoLowAt: null,
          distanceCm: 35.0,
        };
        this.ultrasonics.push(st);
        const trigPort = this.getPort(trig.port);
        trigPort.addListener(() => {
          const isHigh = trigPort.pinState(trig.bit) === PinState.High;
          if (isHigh && !st.lastTrigHigh) {
            st.trigRiseCycle = this.cpu.cycles;
          } else if (!isHigh && st.lastTrigHigh) {
            const widthCycles = this.cpu.cycles - st.trigRiseCycle;
            // Valid HC-SR04 trigger pulse >= 5 us (80 cycles at 16 MHz)
            if (widthCycles >= 64) {
              const delayCycles = 160; // 10 us transducer delay
              const echoUs = Math.max(116, Math.min(23500, Math.round(st.distanceCm * 58.31)));
              st.echoHighAt = this.cpu.cycles + delayCycles;
              st.echoLowAt = st.echoHighAt + echoUs * 16;
            }
          }
          st.lastTrigHigh = isHigh;
        });
      }
    }

    // Configure buzzer toggle listener
    this.buzzerPin = null;
    this.buzzerToggles = 0;
    this.lastBuzzerState = false;
    if (this.peripherals.buzzerPin) {
      const bp = mapArduinoPin(this.peripherals.buzzerPin);
      if (bp) {
        this.buzzerPin = { port: bp.port, bit: bp.bit };
        const bPort = this.getPort(bp.port);
        bPort.addListener(() => {
          const isHigh = bPort.pinState(bp.bit) === PinState.High;
          if (isHigh !== this.lastBuzzerState) {
            this.lastBuzzerState = isHigh;
            this.buzzerToggles++;
          }
        });
      }
    }

    this.initialized = true;
  }

  private applyInputs(input: PinBusIn): void {
    // Digital inputs (skip pins currently driven as outputs by the AVR!)
    for (const [pinName, val] of Object.entries(input.digital)) {
      const m = mapArduinoPin(pinName);
      if (!m) continue;
      const port = this.getPort(m.port);
      const st = port.pinState(m.bit);
      if (st === PinState.Input || st === PinState.InputPullUp) {
        port.setPin(m.bit, val);
      }
    }
    // Analog ADC voltages
    for (const [pinName, volts] of Object.entries(input.analog_v)) {
      const m = mapArduinoPin(pinName);
      if (m && m.adc !== undefined) {
        this.adc.channelValues[m.adc] = Math.max(0, Math.min(5.0, volts));
      }
    }
    // Ultrasonic distances
    for (const u of this.ultrasonics) {
      if (u.id in input.ultrasonic_cm) {
        u.distanceCm = input.ultrasonic_cm[u.id];
      }
    }
  }

  private readPwmDuty(pin: string): { duty: number; freqHz: number } {
    const data = this.cpu.data;
    // ATmega328P register addresses:
    // TCCR0A=0x44 (COM0A1=0x80 -> D6 OCR0A=0x47; COM0B1=0x20 -> D5 OCR0B=0x48)
    // TCCR1A=0x80 (COM1A1=0x80 -> D9 OCR1AL=0x88; COM1B1=0x20 -> D10 OCR1BL=0x8A)
    // TCCR2A=0xB0 (COM2A1=0x80 -> D11 OCR2A=0xB3; COM2B1=0x20 -> D3 OCR2B=0xB4)
    if (pin === "D6" && (data[0x44] & 0x80) !== 0) {
      return { duty: data[0x47] / 255, freqHz: 976.56 };
    }
    if (pin === "D5" && (data[0x44] & 0x20) !== 0) {
      return { duty: data[0x48] / 255, freqHz: 976.56 };
    }
    if (pin === "D9" && (data[0x80] & 0x80) !== 0) {
      return { duty: data[0x88] / 255, freqHz: 490.2 };
    }
    if (pin === "D10" && (data[0x80] & 0x20) !== 0) {
      return { duty: data[0x8a] / 255, freqHz: 490.2 };
    }
    if (pin === "D11" && (data[0xb0] & 0x80) !== 0) {
      return { duty: data[0xb3] / 255, freqHz: 490.2 };
    }
    if (pin === "D3" && (data[0xb0] & 0x20) !== 0) {
      return { duty: data[0xb4] / 255, freqHz: 490.2 };
    }
    const m = mapArduinoPin(pin);
    if (!m) return { duty: 0, freqHz: 0 };
    const high = this.getPort(m.port).pinState(m.bit) === PinState.High;
    return { duty: high ? 1 : 0, freqHz: 0 };
  }

  private sampleOutputs(dtMs: number): PinBusOut {
    const digital: Record<string, boolean> = {};
    const pwm_duty: Record<string, number> = {};
    const pwm_freq_hz: Record<string, number> = {};

    const allPins = [
      "D2", "D3", "D4", "D5", "D6", "D7", "D8", "D9", "D10", "D11", "D12", "D13",
      "A0", "A1", "A2", "A3", "A4", "A5",
    ];
    for (const p of allPins) {
      const m = mapArduinoPin(p)!;
      digital[p] = this.getPort(m.port).pinState(m.bit) === PinState.High;
    }

    for (const pwmPin of ["D3", "D5", "D6", "D9", "D10", "D11"]) {
      const { duty, freqHz } = this.readPwmDuty(pwmPin);
      pwm_duty[pwmPin] = duty;
      pwm_freq_hz[pwmPin] = freqHz;
    }

    const dtSec = Math.max(1e-4, dtMs / 1000);
    const buzzer_hz = this.buzzerToggles >= 2 ? this.buzzerToggles / (2 * dtSec) : 0;
    this.buzzerToggles = 0;

    return {
      digital,
      pwm_duty,
      pwm_freq_hz,
      buzzer_hz,
      lcd_lines: this.lcd.getLines(),
    };
  }

  step(dtMs: number, input: PinBusIn): McuStepResult {
    if (!this.initialized) {
      return {
        pinOut: { digital: {}, pwm_duty: {}, pwm_freq_hz: {}, buzzer_hz: 0, lcd_lines: ["", ""] },
        serialChunk: "",
        cyclesExecuted: 0,
      };
    }

    this.applyInputs(input);

    const startCycles = this.cpu.cycles;
    const targetCycles = startCycles + Math.max(1, Math.round(dtMs * (MHZ16 / 1000)));
    const hasUltra = this.ultrasonics.length > 0;

    while (this.cpu.cycles < targetCycles) {
      avrInstruction(this.cpu);
      this.cpu.tick();

      if (hasUltra) {
        const c = this.cpu.cycles;
        for (let i = 0; i < this.ultrasonics.length; i++) {
          const u = this.ultrasonics[i];
          if (u.echoHighAt !== null && c >= u.echoHighAt) {
            this.getPort(u.echo.port).setPin(u.echo.bit, true);
            u.echoHighAt = null;
          }
          if (u.echoLowAt !== null && c >= u.echoLowAt) {
            this.getPort(u.echo.port).setPin(u.echo.bit, false);
            u.echoLowAt = null;
          }
        }
      }
    }

    const serialChunk = this.serialBuf;
    this.serialBuf = "";

    return {
      pinOut: this.sampleOutputs(dtMs),
      serialChunk,
      cyclesExecuted: this.cpu.cycles - startCycles,
    };
  }
}
