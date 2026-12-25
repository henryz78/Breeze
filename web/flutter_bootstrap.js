{{flutter_js}}
{{flutter_build_config}}

// 部署包自带中文等回退字体（script/web/fetch_fonts.py），没有时用默认的 Google 地址。
const localFonts = new URL('fonts/', document.baseURI).href;
const hasLocalFonts = fetch(`${localFonts}available`, { method: 'HEAD' }).then(
  (response) => response.ok,
  () => false,
);

_flutter.loader.load({
  onEntrypointLoaded: async (engineInitializer) => {
    const config = (await hasLocalFonts) ? { fontFallbackBaseUrl: localFonts } : {};
    const appRunner = await engineInitializer.initializeEngine(config);
    await appRunner.runApp();
  },
});
