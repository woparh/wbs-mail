// Сборка фирменного мастера установки WBS Mail (WPF, .NET Framework 4.8) вокруг NSIS-payload.
//
//   node apps/desktop/installer/build-installer.mjs [--payload <nsis.exe>] [--out <final.exe>]
//
// Шаги: компиляция WPF-оболочки csc.exe с ресурсами (XAML, LICENSE, ANS, иконка),
// приклеивание NSIS-установщика Tauri [payload][int64 len]["WBSMAIL1"],
// при наличии TAURI_SIGNING_PRIVATE_KEY — подпись minisign (tauri signer sign).
// ВАЖНО: подписывается и кладётся в latest.json именно внешний exe (мастер), а не внутренний NSIS.
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const DESKTOP = resolve(HERE, "..");
const REPO = resolve(DESKTOP, "..", "..");
const BUILD = join(HERE, "build");
const TAUPE_CONF = JSON.parse(readFileSync(join(DESKTOP, "src-tauri", "tauri.conf.json"), "utf8"));
const VERSION = TAUPE_CONF.version;
const PRODUCT = "WBS-Mail";
const MAGIC = "WBSMAIL1";

const args = process.argv.slice(2);
function opt(name, fallback) {
  const i = args.indexOf(name);
  return i >= 0 && args[i + 1] ? args[i + 1] : fallback;
}
const payloadPath = resolve(
  opt("--payload", join(DESKTOP, "src-tauri", "target", "release", "bundle", "nsis", `WBS Mail_${VERSION}_x64-setup.exe`))
);
const outPath = opt("--out", "");
const CSC = "C:\\Windows\\Microsoft.NET\\Framework64\\v4.0.30319\\csc.exe";
const FW = "C:\\Windows\\Microsoft.NET\\Framework64\\v4.0.30319";
const WPF = join(FW, "WPF");

function fail(message) {
  console.error("FAIL: " + message);
  process.exit(1);
}

for (const p of [
  payloadPath,
  join(HERE, "Installer.xaml"),
  join(HERE, "Installer.cs"),
  join(HERE, "LICENSE.txt"),
  join(DESKTOP, "src", "assets", "ANS-Regular.otf"),
  join(DESKTOP, "src-tauri", "icons", "128x128@2x.png"),
  join(DESKTOP, "src-tauri", "icons", "icon.ico"),
  CSC,
]) {
  if (!existsSync(p)) fail("не найден файл: " + p);
}

if (!existsSync(BUILD)) mkdirSync(BUILD, { recursive: true });
if (!existsSync(join(BUILD, "assets"))) mkdirSync(join(BUILD, "assets"), { recursive: true });

copyFileSync(join(HERE, "Installer.xaml"), join(BUILD, "Installer.xaml"));
copyFileSync(join(HERE, "LICENSE.txt"), join(BUILD, "LICENSE.txt"));
copyFileSync(join(HERE, "Installer.cs"), join(BUILD, "Installer.cs"));
copyFileSync(join(DESKTOP, "src", "assets", "ANS-Regular.otf"), join(BUILD, "assets", "ANS-Regular.otf"));
copyFileSync(join(DESKTOP, "src-tauri", "icons", "128x128@2x.png"), join(BUILD, "assets", "brand.png"));
copyFileSync(join(DESKTOP, "src-tauri", "icons", "icon.ico"), join(BUILD, "assets", "icon.ico"));

writeFileSync(
  join(BUILD, "VersionInfo.cs"),
  `using System.Reflection;
[assembly: AssemblyTitle("WBS Mail Setup")]
[assembly: AssemblyDescription("WBS Mail ${VERSION} - installer - WopBlockStudio")]
[assembly: AssemblyCompany("WopBlockStudio")]
[assembly: AssemblyProduct("WBS Mail")]
[assembly: AssemblyCopyright("Copyright (c) 2026 WopBlockStudio (WBS)")]
[assembly: AssemblyVersion("${VERSION}.0")]
[assembly: AssemblyFileVersion("${VERSION}.0")]
[assembly: AssemblyInformationalVersion("WBS Mail ${VERSION} - WopBlockStudio WBS")]
`,
  "utf8"
);

const stubPath = join(BUILD, "WBSMailSetup.exe");
const compile = spawnSync(
  CSC,
  [
    "/nologo",
    "/optimize+",
    "/target:winexe",
    "/platform:anycpu",
    "/out:WBSMailSetup.exe",
    "/win32icon:assets\\icon.ico",
    `/r:${join(WPF, "PresentationFramework.dll")}`,
    `/r:${join(WPF, "PresentationCore.dll")}`,
    `/r:${join(WPF, "WindowsBase.dll")}`,
    `/r:${join(FW, "System.Xaml.dll")}`,
    `/r:${join(FW, "System.Windows.Forms.dll")}`,
    `/r:${join(FW, "System.Drawing.dll")}`,
    `/r:${join(FW, "Microsoft.CSharp.dll")}`,
    `/r:${join(FW, "System.Core.dll")}`,
    "/resource:Installer.xaml,Installer.xaml",
    "/resource:LICENSE.txt,LICENSE.txt",
    "/resource:assets\\ANS-Regular.otf,fonts/ANS-Regular.otf",
    "/resource:assets\\brand.png,brand.png",
    "VersionInfo.cs",
    "Installer.cs",
  ],
  { cwd: BUILD, encoding: "utf8" }
);
if (compile.status !== 0) {
  console.error(compile.stdout || "");
  console.error(compile.stderr || "");
  fail("csc.exe не собрал мастер установки");
}
console.log(`compiled stub: ${stubPath} (${readFileSync(stubPath).length} bytes)`);

const payload = readFileSync(payloadPath);
const stub = readFileSync(stubPath);
if (payload.length < 65536) fail("NSIS payload слишком мал: " + payload.length);
if (!payload.includes(Buffer.from("Nullsoft"))) fail("payload не похож на NSIS-установщик: " + payloadPath);
const tail = Buffer.alloc(16);
tail.writeBigInt64LE(BigInt(payload.length), 0);
tail.write(MAGIC, 8, "ascii");
const finalExe = join(BUILD, `${PRODUCT}-${VERSION}-x64-setup.exe`);
writeFileSync(finalExe, Buffer.concat([stub, payload, tail]));
console.log(`built installer: ${finalExe} (${readFileSync(finalExe).length} bytes, payload ${payload.length})`);

const key = process.env.TAURI_SIGNING_PRIVATE_KEY || process.env.TAURI_SIGNING_PRIVATE_KEY_PATH;
let sigPath = "";
if (key) {
  const tauriJs = join(DESKTOP, "node_modules", "@tauri-apps", "cli", "tauri.js");
  if (!existsSync(tauriJs)) fail("не найден tauri CLI: " + tauriJs);
  const signEnv = { ...process.env };
  // TAURI_SIGNING_PRIVATE_KEY может быть как содержимым ключа (base64), так и путём к файлу.
  const rawKey = process.env.TAURI_SIGNING_PRIVATE_KEY;
  if (rawKey && existsSync(rawKey)) signEnv.TAURI_SIGNING_PRIVATE_KEY = readFileSync(rawKey, "utf8").trim();
  const sign = spawnSync(process.execPath, [tauriJs, "signer", "sign", "--app-version", VERSION, finalExe], {
    cwd: DESKTOP,
    env: signEnv,
    encoding: "utf8",
  });
  if (sign.status !== 0) {
    console.error(sign.stdout || "");
    console.error(sign.stderr || "");
    fail("tauri signer sign завершился с ошибкой");
  }
  sigPath = finalExe + ".sig";
  if (!existsSync(sigPath)) fail("подпись не создана: " + sigPath);
  console.log(`signed: ${sigPath} (${readFileSync(sigPath).length} bytes)`);
} else {
  console.log("no TAURI_SIGNING_PRIVATE_KEY in env: signature skipped");
}

if (outPath) {
  const out = resolve(outPath);
  mkdirSync(dirname(out), { recursive: true });
  copyFileSync(finalExe, out);
  console.log(`copied: ${out}`);
  if (sigPath) {
    copyFileSync(sigPath, out + ".sig");
    console.log(`copied: ${out}.sig`);
  }
}
