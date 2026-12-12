// sources.muzic.stream: pick between the two GitHub topics. German or English after ?lang=, else the browser language; logo and language menu look like the website's.
const TEXT = {
  en: {
    name: "English",
    language: "Language",
    title: "What are you looking for?",
    lists: "Source Lists",
    listsText: "Collections of many sources, added with one address.",
    hint: "Probably what you are looking for",
    sources: "Sources",
    sourcesText: "Single sources, for example to add just one or to see how they are built.",
  },
  de: {
    name: "Deutsch",
    language: "Sprache",
    title: "Was suchst du?",
    lists: "Source Lists",
    listsText: "Sammlungen mit vielen Quellen, mit einer Adresse hinzugefügt.",
    hint: "Wahrscheinlich das, was du suchst",
    sources: "Sources",
    sourcesText: "Einzelne Quellen, zum Beispiel um nur eine hinzuzufügen oder ihren Aufbau anzusehen.",
  },
};

const page = (lang, t) => `<!doctype html>
<html lang="${lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>MuzicStream Sources</title>
<link rel="icon" href="https://muzic.stream/icon.svg" type="image/svg+xml">
<link rel="stylesheet" href="https://muzic.stream/fonts/fonts.css">
<style>
*{box-sizing:border-box;margin:0;padding:0}
body{font-family:"Open Sans",system-ui,sans-serif;line-height:1.5;color:#e7eef6;background:#192332;min-height:100vh;display:flex;flex-direction:column;padding:22px}
main{flex:1;display:flex;flex-direction:column;justify-content:center;align-items:center;gap:16px;padding:34px 0}
h1{font-size:1.6rem}
a{display:block;max-width:30rem;width:100%;padding:22px;border:2px solid #4a5f8a;border-radius:14px;background:#243650;color:inherit;text-decoration:none}
a:hover,a:focus-visible{border-color:#f0484e;outline:none}
a.main{border-color:#f0484e}
h2{font-size:1.2rem}
p{color:#c3ccd8}
main span{display:inline-block;margin-bottom:8px;padding:2px 10px;border-radius:9px;background:#f0484e;color:#fff;font-size:.8rem;font-weight:700}
.logo{align-self:flex-start;display:flex;width:auto;align-items:center;gap:8px;height:48px;padding:0 12px 0 9px;border:0;border-radius:11px;background:#f0484e;box-shadow:inset 0 0 0 3px rgba(255,255,255,.14);color:#fff;font-weight:800}
.logo svg{width:20px;height:20px;fill:currentColor}
.logo b{font-size:24px;letter-spacing:-.6px;line-height:1}
.logo small{font-size:8.5px;line-height:1.05;letter-spacing:.6px;text-transform:uppercase;border-left:2px solid rgba(255,255,255,.55);padding-left:7px}
@media (min-width:992px){.logo{height:58px;padding:0 15px 0 12px;border-radius:13px}.logo b{font-size:30px}.logo svg{width:24px;height:24px}.logo small{font-size:10px}}
details{align-self:center;position:relative}
summary{list-style:none;cursor:pointer;background:#fff;color:#3b3d40;border-radius:9px;padding:8px 17px;font-size:.9rem}
summary::-webkit-details-marker{display:none}
summary::after{content:" ▾"}
details div{position:absolute;bottom:calc(100% + 8px);left:50%;transform:translateX(-50%);width:200px;padding:11px;border-radius:14px;background:#1f2d43;border:1px solid #4a5f8a}
details div a{display:block;width:100%;padding:8px 16px;border:0;border-radius:9px;background:none}
details div a[aria-current]{background:rgba(240,72,78,.18);color:#f0484e}
</style>
</head>
<body>
<a class="logo" href="https://muzic.stream" aria-label="MuzicStream"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7 4.6v14.8a1 1 0 0 0 1.53.85l11.6-7.4a1 1 0 0 0 0-1.7L8.53 3.75A1 1 0 0 0 7 4.6z"/></svg><b>MUZIC</b><small>Muzic<br>Stream</small></a>
<main>
<h1>${t.title}</h1>
<a class="main" href="https://github.com/topics/muzicstream-source-lists" target="_blank" rel="noopener"><span>${t.hint}</span><h2>${t.lists}</h2><p>${t.listsText}</p></a>
<a href="https://github.com/topics/muzicstream-sources" target="_blank" rel="noopener"><h2>${t.sources}</h2><p>${t.sourcesText}</p></a>
</main>
<details>
<summary aria-label="${t.language}">${t.name}</summary>
<div>${Object.entries(TEXT).map(([l, x]) => `<a href="?lang=${l}" lang="${l}"${l === lang ? ' aria-current="true"' : ""}>${x.name}</a>`).join("")}</div>
</details>
</body>
</html>`;

export default {
  fetch(request) {
    const url = new URL(request.url);
    if (url.pathname !== "/") return Response.redirect(new URL("/", url), 302);
    const chosen = url.searchParams.get("lang");
    const browser = request.headers.get("accept-language")?.toLowerCase().startsWith("de") ? "de" : "en";
    const lang = chosen === "de" || chosen === "en" ? chosen : browser;
    return new Response(page(lang, TEXT[lang]), {
      headers: { "content-type": "text/html; charset=utf-8", vary: "accept-language" },
    });
  },
};
