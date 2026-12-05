/*
 * Forma Studio Golden Benchmark 1: DC Motor + 12T:24T Gear Pair + T8x8 Leadscrew Bench
 * Reverses carriage automatically between Top Endstop (D3) and Bottom Endstop (D4),
 * reports direction & Shunt ADC (A0) to Serial and I2C LCD 16x2 (0x27).
 */
#include <Wire.h>
#include <LiquidCrystal_I2C.h>

const int PIN_TOP_LIMIT = 3;
const int PIN_BOT_LIMIT = 4;
const int PIN_MOTOR_IN1 = 5;
const int PIN_MOTOR_ENA = 6;
const int PIN_MOTOR_IN2 = 7;
const int PIN_LED_FWD   = 11;
const int PIN_LED_REV   = 12;
const int PIN_CURRENT   = A0;

LiquidCrystal_I2C lcd(0x27, 16, 2);

bool goingUp = true;
unsigned long lastLog = 0;

void applyMotor() {
  if (goingUp) {
    digitalWrite(PIN_MOTOR_IN1, HIGH);
    digitalWrite(PIN_MOTOR_IN2, LOW);
    digitalWrite(PIN_LED_FWD, HIGH);
    digitalWrite(PIN_LED_REV, LOW);
  } else {
    digitalWrite(PIN_MOTOR_IN1, LOW);
    digitalWrite(PIN_MOTOR_IN2, HIGH);
    digitalWrite(PIN_LED_FWD, LOW);
    digitalWrite(PIN_LED_REV, HIGH);
  }
  analogWrite(PIN_MOTOR_ENA, 230);
}

void setup() {
  Serial.begin(115200);
  pinMode(PIN_TOP_LIMIT, INPUT_PULLUP);
  pinMode(PIN_BOT_LIMIT, INPUT_PULLUP);
  pinMode(PIN_MOTOR_IN1, OUTPUT);
  pinMode(PIN_MOTOR_IN2, OUTPUT);
  pinMode(PIN_MOTOR_ENA, OUTPUT);
  pinMode(PIN_LED_FWD, OUTPUT);
  pinMode(PIN_LED_REV, OUTPUT);

  lcd.init();
  lcd.backlight();
  lcd.setCursor(0, 0);
  lcd.print("BENCH 2:1 T8x8  ");
  applyMotor();
  Serial.println(F("[BENCH] Started 12T:24T + T8x8 Reversing Test"));
}

void loop() {
  bool topHit = (digitalRead(PIN_TOP_LIMIT) == LOW);
  bool botHit = (digitalRead(PIN_BOT_LIMIT) == LOW);

  if (goingUp && topHit) {
    goingUp = false;
    applyMotor();
    Serial.print(F("[BENCH] "));
    Serial.print(millis());
    Serial.println(F(" ms: Hit TOP endstop -> REVERSE"));
  } else if (!goingUp && botHit) {
    goingUp = true;
    applyMotor();
    Serial.print(F("[BENCH] "));
    Serial.print(millis());
    Serial.println(F(" ms: Hit BOT endstop -> FORWARD"));
  }

  unsigned long now = millis();
  if (now - lastLog >= 250) {
    lastLog = now;
    int adc = analogRead(PIN_CURRENT);
    lcd.setCursor(0, 1);
    lcd.print(goingUp ? "UP  " : "DOWN");
    lcd.print(" A0:");
    lcd.print(adc);
    lcd.print("     ");
  }
}
