// 按需加载 Temporal：只有真正用到它的插件才付出约 1 MB 内存与解析时间。
(() => {
  const load = globalThis.__host_load_temporal;
  delete globalThis.__host_load_temporal;
  if (typeof load !== "function" || typeof globalThis.Temporal !== "undefined") return;

  const slots = [
    [globalThis, "Temporal"],
    [Intl, "DateTimeFormat"],
    [Date.prototype, "toTemporalInstant"],
  ].map(([target, key]) => [target, key, Object.getOwnPropertyDescriptor(target, key)]);
  let loaded = false;

  // 完整脚本要在原始环境上执行：先撤掉占位，再由它自己安装。
  const restore = () => {
    for (const [target, key, original] of slots) {
      delete target[key];
      if (original) Object.defineProperty(target, key, original);
    }
  };
  const ensure = () => {
    if (loaded) return;
    loaded = true;
    restore();
    load();
  };

  for (const [target, key] of slots) {
    Object.defineProperty(target, key, {
      configurable: true,
      enumerable: false,
      get() {
        ensure();
        return target[key];
      },
      set(value) {
        ensure();
        Object.defineProperty(target, key, {
          value, writable: true, configurable: true, enumerable: false,
        });
      },
    });
  }
})();
