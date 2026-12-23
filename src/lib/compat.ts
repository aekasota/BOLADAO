// What macOS 12.0 to 12.2 (Safari 15.1 to 15.3) lacks and the app or a dependency calls. The build
// target only rewrites syntax. Every newer WebView has all three, so nothing here runs there.

if (!Array.prototype.at) {
  const at = function <T>(this: ArrayLike<T>, index: number): T | undefined {
    const i = Math.trunc(index) || 0;
    return this[i < 0 ? this.length + i : i];
  };
  Object.defineProperty(Array.prototype, "at", { value: at, writable: true, configurable: true });
}

if (!Object.hasOwn) {
  Object.defineProperty(Object, "hasOwn", {
    value: (object: object, key: PropertyKey) => Object.prototype.hasOwnProperty.call(object, key),
    writable: true,
    configurable: true,
  });
}

if (typeof crypto !== "undefined" && !crypto.randomUUID) {
  const randomUUID = () => {
    const bytes = crypto.getRandomValues(new Uint8Array(16));
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
    return [hex.slice(0, 8), hex.slice(8, 12), hex.slice(12, 16), hex.slice(16, 20), hex.slice(20)].join("-");
  };
  Object.defineProperty(crypto, "randomUUID", { value: randomUUID, writable: true, configurable: true });
}
