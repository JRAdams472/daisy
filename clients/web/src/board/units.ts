/** Canonical internal unit: millimetres. Imperial is display/input only. */

import type { UnitSystem } from '../types';

export const MM_PER_INCH = 25.4;

export function inchesToMm(inches: number): number {
  return inches * MM_PER_INCH;
}

export function mmToInches(mm: number): number {
  return mm / MM_PER_INCH;
}

export const DRAFTING_INCREMENT_MM: Record<UnitSystem, number> = {
  metric: 5,
  imperial: MM_PER_INCH / 4,
};

function gcd(a: number, b: number): number {
  return b === 0 ? a : gcd(b, a % b);
}

export function formatLength(mm: number, system: UnitSystem): string {
  if (system === 'metric') return `${(mm / 10).toFixed(1)} cm`;
  const totalInches = mmToInches(mm);
  const negative = totalInches < 0;
  const abs = Math.abs(totalInches);
  const whole = Math.floor(abs);
  const sixteenths = Math.round((abs - whole) * 16);
  if (sixteenths === 0) return `${negative ? '-' : ''}${whole}"`;
  if (sixteenths === 16) return `${negative ? '-' : ''}${whole + 1}"`;
  const d = gcd(sixteenths, 16);
  const num = sixteenths / d;
  const den = 16 / d;
  const sign = negative ? '-' : '';
  return whole > 0 ? `${sign}${whole} ${num}/${den}"` : `${sign}${num}/${den}"`;
}

export function parseLength(input: string, system: UnitSystem): number {
  const trimmed = input.trim().replace(/["']+$/, '');
  const value = parseLengthNumber(trimmed);
  if (value === null) throw new Error(`Cannot parse length: "${input}"`);
  return system === 'metric' ? value * 10 : inchesToMm(value);
}

function parseLengthNumber(input: string): number | null {
  const mixed = input.match(/^(-?\d+(?:\.\d+)?)\s+(\d+)\s*\/\s*(\d+)$/);
  if (mixed) {
    const sign = mixed[1].startsWith('-') ? -1 : 1;
    return parseFloat(mixed[1]) + sign * (parseInt(mixed[2], 10) / parseInt(mixed[3], 10));
  }
  const frac = input.match(/^(\d+)\s*\/\s*(\d+)$/);
  if (frac) return parseInt(frac[1], 10) / parseInt(frac[2], 10);
  const num = parseFloat(input);
  return Number.isFinite(num) ? num : null;
}
