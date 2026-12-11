import { existsSync } from "node:fs";
import { execFileSync, execSync, spawn } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const projectRoot = path.resolve(__dirname, "..");

function hasClInPath(env) {
  try {
    execFileSync("where.exe", ["cl.exe"], { env, stdio: "ignore" });
    return true;
  } catch {
    return false;
  }
}

function findVcvars64() {
  const roots = [
    process.env["ProgramFiles(x86)"] || "C:\\Program Files (x86)",
    process.env["ProgramFiles"] || "C:\\Program Files"
  ];
  const years = ["2022", "2019"];
  const editions = ["BuildTools", "Community", "Professional", "Enterprise"];

  for (const root of roots) {
    for (const year of years) {
      for (const edition of editions) {
        const candidate = path.join(
          root,
          "Microsoft Visual Studio",
          year,
          edition,
          "VC",
          "Auxiliary",
          "Build",
          "vcvars64.bat"
        );
        if (existsSync(candidate)) {
          return candidate;
        }
      }
    }
  }
  return null;
}

function mergeEnvCaseInsensitive(baseEnv, key, value) {
  const lower = key.toLowerCase();
  for (const existingKey of Object.keys(baseEnv)) {
    if (existingKey.toLowerCase() === lower) {
      delete baseEnv[existingKey];
    }
  }
  baseEnv[key] = value;
}

function loadMsvcEnv(baseEnv) {
  if (process.platform !== "win32") return baseEnv;
  if (baseEnv.VCINSTALLDIR && hasClInPath(baseEnv)) return baseEnv;
  if (hasClInPath(baseEnv)) return baseEnv;

  const vcvars = findVcvars64();
  if (!vcvars) {
    console.warn("[run-tauri] 未找到 vcvars64.bat，将尝试使用当前环境变量运行。");
    return baseEnv;
  }

  const output = execSync(
    `call "${vcvars}" >nul 2>&1 && set`,
    { shell: "cmd.exe", encoding: "utf8", env: baseEnv, maxBuffer: 10 * 1024 * 1024 }
  );

  const nextEnv = { ...baseEnv };
  for (const rawLine of output.split(/\r?\n/)) {
    const idx = rawLine.indexOf("=");
    if (idx <= 0) continue;
    const key = rawLine.slice(0, idx);
    const val = rawLine.slice(idx + 1);
    mergeEnvCaseInsensitive(nextEnv, key, val);
  }
  return nextEnv;
}

const env = loadMsvcEnv({ ...process.env });
const tauriCliEntry = path.join(projectRoot, "node_modules", "@tauri-apps", "cli", "tauri.js");
const args = process.argv.slice(2);

const child = spawn(process.execPath, [tauriCliEntry, ...args], {
  cwd: projectRoot,
  env,
  stdio: "inherit"
});

child.on("exit", (code, signal) => {
  if (signal) {
    process.kill(process.pid, signal);
    return;
  }
  process.exit(code ?? 0);
});
