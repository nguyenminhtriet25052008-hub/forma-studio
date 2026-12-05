/**
 * Web Worker hosting the 16 MHz ATmega328P `AvrAtmega328pAdapter` off the UI thread.
 */
import { AvrAtmega328pAdapter } from "./avrCore";
import type { McuPeripheralConfig, PinBusIn } from "./mcuAdapter";

const adapter = new AvrAtmega328pAdapter();

type WorkerReq =
  | { id: number; cmd: "load"; hex: string; peripherals?: McuPeripheralConfig }
  | { id: number; cmd: "step"; dtMs: number; input: PinBusIn }
  | { id: number; cmd: "reset" };

self.onmessage = (ev: MessageEvent<WorkerReq>) => {
  const msg = ev.data;
  try {
    if (msg.cmd === "load") {
      adapter.loadHex(msg.hex, msg.peripherals);
      self.postMessage({ id: msg.id, ok: true });
    } else if (msg.cmd === "reset") {
      adapter.reset();
      self.postMessage({ id: msg.id, ok: true });
    } else if (msg.cmd === "step") {
      const res = adapter.step(msg.dtMs, msg.input);
      self.postMessage({ id: msg.id, ok: true, result: res });
    }
  } catch (err) {
    self.postMessage({ id: msg.id, ok: false, error: String(err) });
  }
};
