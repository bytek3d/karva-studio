// CI'daki imza anahtarı uygulamadaki açık anahtarın eşi mi: değilse kurulu uygulamalar yayını kabul etmez
import { execSync } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const key = process.env.TAURI_SIGNING_PRIVATE_KEY?.trim();
if (!key) throw new Error("TAURI_SIGNING_PRIVATE_KEY eklenmemiş");
const file = join(mkdtempSync(join(tmpdir(), "imza-")), "deneme.txt");
writeFileSync(file, "deneme");
// anahtar ortamdan okunur, komut satırına ve günlüğe yazılmaz
try {
  execSync(`npx tauri signer sign "${file}"`, { stdio: "ignore" });
} catch {
  throw new Error("Anahtarla imzalanamadı: Secret içeriği karva-studio.key dosyasının içeriği olmalı");
}
// ikinci satır: 2 bayt tür, 8 bayt anahtar kimliği
const id = (b64) => Buffer.from(Buffer.from(b64.trim(), "base64").toString().split("\n")[1], "base64").subarray(2, 10).toString("hex");
const pub = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8")).plugins.updater.pubkey;
if (id(readFileSync(file + ".sig", "utf8")) !== id(pub)) throw new Error("Anahtar uygulamadaki açık anahtarla eşleşmiyor");
console.log("İmza anahtarı doğru");
