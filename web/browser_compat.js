// 浏览器行为与 App 的差异，在 Flutter 启动前补齐。

// 剪贴板接口只在 https 或 localhost 下提供；局域网用 http 访问时退回旧的复制命令。
if (!navigator.clipboard) {
  const copy = (text) => {
    const focused = document.activeElement;
    const area = document.createElement('textarea');
    area.value = text;
    area.style.cssText = 'position:fixed;top:0;left:0;opacity:0';
    document.body.append(area);
    area.select();
    const copied = document.execCommand('copy');
    area.remove();
    focused?.focus?.({ preventScroll: true });
    return copied;
  };
  Object.defineProperty(navigator, 'clipboard', {
    value: {
      // 复制命令要在点击过程中执行；长按触发时手指还没抬起，等抬起后再试一次。
      writeText: (text) =>
        copy(text)
          ? Promise.resolve()
          : new Promise((resolve) => {
              const lifted = ['pointerup', 'touchend'];
              const retry = () => {
                if (!copy(text)) return;
                lifted.forEach((name) => removeEventListener(name, retry, true));
                resolve();
              };
              lifted.forEach((name) => addEventListener(name, retry, true));
            }),
      readText: () => Promise.reject(new Error('clipboard is not readable over http')),
    },
  });
}

// App 里右键没有系统菜单；输入框保留，方便粘贴。
addEventListener('contextmenu', (event) => {
  const editable = 'input, textarea, [contenteditable="true"]';
  const target = event.composedPath()[0];
  const active = document.activeElement;
  if (target?.closest?.(editable) || active?.matches?.(editable)) return;
  event.preventDefault();
});
