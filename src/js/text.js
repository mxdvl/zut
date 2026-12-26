// Text and bytes: `TextEncoder`, `TextDecoder` (UTF-8 only), `atob` and `btoa`.
// https://encoding.spec.whatwg.org/ and https://infra.spec.whatwg.org/#forgiving-base64

/**
 * What this file gives to the others.
 *
 * @typedef {object} Text
 * @property {new () => { encode(text?: string): Uint8Array<ArrayBuffer> }} TextEncoder
 * @property {new () => { decode(input?: Bytes): string }} TextDecoder
 * @property {(base64: string) => string} atob
 * @property {(binary: string) => string} btoa
 */

/** @typedef {ArrayBufferLike | ArrayBufferView} Bytes */

(/** @returns {Text} */ function () {
  "use strict";

  const REPLACEMENT = 0xfffd;

  class TextEncoder {
    get encoding() {
      return "utf-8";
    }

    /** @param {string} text */
    encode(text = "") {
      const input = String(text);
      // One UTF-16 unit never needs more than three bytes.
      const bytes = new Uint8Array(input.length * 3);
      const { written } = this.encodeInto(input, bytes);
      return bytes.slice(0, written);
    }

    /**
     * @param {string} text
     * @param {Uint8Array} bytes
     */
    encodeInto(text, bytes) {
      let read = 0;
      let written = 0;
      for (const character of String(text)) {
        const encoded = encodeCodePoint(character.codePointAt(0) ?? REPLACEMENT);
        if (written + encoded.length > bytes.length) break;
        for (const byte of encoded) bytes[written++] = byte;
        read += character.length;
      }
      return { read, written };
    }
  }

  /**
   * @param {number} point
   * @returns {number[]}
   */
  const encodeCodePoint = (point) => {
    const last = (/** @type {number} */ shift) => 0x80 | ((point >> shift) & 0x3f);
    if (point < 0x80) return [point];
    if (point < 0x800) return [0xc0 | (point >> 6), last(0)];
    // Half a surrogate pair isn't a character.
    if (point >= 0xd800 && point <= 0xdfff) return encodeCodePoint(REPLACEMENT);
    if (point < 0x10000) return [0xe0 | (point >> 12), last(6), last(0)];
    return [0xf0 | (point >> 18), last(12), last(6), last(0)];
  };

  class TextDecoder {
    /**
     * @param {string} label
     * @param {{ fatal?: boolean, ignoreBOM?: boolean }} options
     */
    constructor(label = "utf-8", { fatal = false, ignoreBOM = false } = {}) {
      const name = String(label).trim().toLowerCase();
      if (!["utf-8", "utf8", "unicode-1-1-utf-8"].includes(name)) {
        throw new RangeError(`TextDecoder only supports utf-8, not ${label}`);
      }
      this.encoding = "utf-8";
      this.fatal = Boolean(fatal);
      this.ignoreBOM = Boolean(ignoreBOM);
    }

    /**
     * @param {Bytes} input
     * @param {{ stream?: boolean }} options
     */
    decode(input = new Uint8Array(), { stream = false } = {}) {
      if (stream) throw new Error("TextDecoder can't decode streams yet");

      const bytes = toBytes(input);
      const hasMark = bytes[0] === 0xef && bytes[1] === 0xbb && bytes[2] === 0xbf;
      const start = hasMark && !this.ignoreBOM ? 3 : 0;

      /** @type {string[]} */
      const chunks = [];
      /** @type {number[]} */
      let points = [];
      for (let index = start; index < bytes.length; ) {
        const { point, length } = decodeCodePoint(bytes, index);
        if (point === undefined && this.fatal) throw new TypeError("The data isn't valid UTF-8");
        points.push(point ?? REPLACEMENT);
        index += length;
        // Spreading too many arguments at once would overflow the stack.
        if (points.length === 4096) {
          chunks.push(String.fromCodePoint(...points));
          points = [];
        }
      }
      return chunks.join("") + String.fromCodePoint(...points);
    }
  }

  /** @param {Bytes} input */
  const toBytes = (input) =>
    ArrayBuffer.isView(input)
      ? new Uint8Array(input.buffer, input.byteOffset, input.byteLength)
      : new Uint8Array(input);

  /**
   * `point` is missing when the bytes are invalid; `length` says how many to skip.
   *
   * @param {Uint8Array} bytes
   * @param {number} index
   * @returns {{ point?: number, length: number }}
   */
  const decodeCodePoint = (bytes, index) => {
    const first = bytes[index] ?? 0;
    if (first < 0x80) return { point: first, length: 1 };

    const size = first >= 0xf0 ? 4 : first >= 0xe0 ? 3 : 2;
    if (first < 0xc2 || first > 0xf4) return { length: 1 };

    let point = first & (0x7f >> size);
    for (let offset = 1; offset < size; offset++) {
      // Running out of bytes counts as finding a wrong one.
      const byte = bytes[index + offset] ?? 0;
      const [low, high] = offset === 1 ? secondByteRange(first) : [0x80, 0xbf];
      if (!(byte >= low && byte <= high)) return { length: offset };
      point = (point << 6) | (byte & 0x3f);
    }
    return { point, length: size };
  };

  /**
   * Rules out overlong forms, surrogates, and anything past U+10FFFF.
   *
   * @param {number} first
   * @returns {[low: number, high: number]}
   */
  const secondByteRange = (first) => {
    if (first === 0xe0) return [0xa0, 0xbf];
    if (first === 0xed) return [0x80, 0x9f];
    if (first === 0xf0) return [0x90, 0xbf];
    if (first === 0xf4) return [0x80, 0x8f];
    return [0x80, 0xbf];
  };

  const ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

  // Both work on "binary strings", where each character stands for one byte.

  /** @param {string} binary */
  const btoa = (binary) => {
    const bytes = Array.from(String(binary), (character) => character.charCodeAt(0));
    if (bytes.some((byte) => byte > 0xff)) throw invalidCharacter("btoa only takes bytes");

    const groups = Array.from({ length: Math.ceil(bytes.length / 3) }, (_, index) => {
      const [first = 0, second, third] = bytes.slice(index * 3, index * 3 + 3);
      const bits = (first << 16) | ((second ?? 0) << 8) | (third ?? 0);
      const letters = [18, 12, 6, 0].map((shift) => ALPHABET[(bits >> shift) & 63]);
      if (second === undefined) return `${letters[0]}${letters[1]}==`;
      if (third === undefined) return `${letters[0]}${letters[1]}${letters[2]}=`;
      return letters.join("");
    });
    return groups.join("");
  };

  /** @param {string} base64 */
  const atob = (base64) => {
    const compact = String(base64).replace(/[\t\n\f\r ]/g, "");
    const letters = compact.length % 4 === 0 ? compact.replace(/={1,2}$/, "") : compact;
    if (letters.length % 4 === 1 || /[^A-Za-z0-9+/]/.test(letters)) {
      throw invalidCharacter("atob was given invalid base64");
    }

    const groups = Array.from({ length: Math.ceil(letters.length / 4) }, (_, index) => {
      const group = letters.slice(index * 4, index * 4 + 4);
      const bits = Array.from(group.padEnd(4, "A"), (letter) => ALPHABET.indexOf(letter))
        .reduce((total, value) => (total << 6) | value, 0);
      const bytes = [bits >> 16, (bits >> 8) & 0xff, bits & 0xff];
      return String.fromCharCode(...bytes.slice(0, group.length - 1));
    });
    return groups.join("");
  };

  /** @param {string} message */
  const invalidCharacter = (message) =>
    Object.assign(new Error(message), { name: "InvalidCharacterError" });

  return { TextEncoder, TextDecoder, atob, btoa };
})
