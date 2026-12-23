// Yayın dosyalarını düzenler ve uygulamanın okuduğu latest.json'u yazar: node scripts/latest-json.mjs <klasör> <etiket>
import { readdirSync, readFileSync, renameSync, unlinkSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";

const [dir, tag] = process.argv.slice(2);
const version = tag.replace(/^v/, "");
const list = () => readdirSync(dir, { recursive: true, withFileTypes: true }).filter((e) => e.isFile()).map((e) => join(e.parentPath, e.name));

// GitHub dosya adındaki boşluğu noktaya çevirir: adres tutsun diye önceden çevrilir. Mac paketinin adında sürüm yoktur
for (const f of list()) {
  const name = basename(f).replaceAll(" ", ".").replace(/\.app\.tar\.gz/, `_${version}_aarch64.app.tar.gz`);
  renameSync(f, join(dirname(f), name));
}

const KINDS = { "windows-x86_64": /_x64-setup\.exe$/, "darwin-aarch64": /_aarch64\.app\.tar\.gz$/, "linux-x86_64": /_amd64\.AppImage$/ };
const files = list();
const platforms = {};
for (const [os, kind] of Object.entries(KINDS)) {
  const hit = files.filter((f) => kind.test(f));
  // macOS paketi her yayında çıkmaz
  if (!hit.length && os.startsWith("darwin")) continue;
  if (hit.length !== 1) throw new Error(`${os}: 1 paket beklendi, ${hit.length} bulundu`);
  platforms[os] = {
    signature: readFileSync(hit[0] + ".sig", "utf8").trim(),
    url: `https://github.com/bytek3d/karva-studio/releases/download/${tag}/${encodeURIComponent(basename(hit[0]))}`,
  };
}
// imza latest.json'un içinde gider, ayrı dosya yayımlanmaz
files.filter((f) => f.endsWith(".sig")).forEach((f) => unlinkSync(f));
writeFileSync(join(dir, "latest.json"), JSON.stringify({ version, pub_date: new Date().toISOString(), platforms }, null, 2));
console.log(Object.entries(platforms).map(([k, v]) => `${k} ${v.url}`).join("\n"));
