use std::path::Path;
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

pub fn register_shortcut(app: &AppHandle, hotkey: &str) -> Result<(), String> {
    let handle = app.clone();
    app.global_shortcut()
        .on_shortcut(hotkey, move |_app, _shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                crate::toggle_main_window(&handle);
            }
        })
        .map_err(|e| e.to_string())
}

const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const AUTOSTART_VALUE_NAME: &str = "Prompt Booster";

/// 标准化 Windows 路径用于比较：
/// 去掉首尾空白与成对双引号、去掉 `\\?\` 前缀、`/` 替换为 `\`、
/// 去掉尾部多余的 `\`（盘符根目录如 `c:\` 除外）、转为小写。
fn normalize_win_path(raw: &str) -> String {
    let mut s = raw.trim().to_string();

    // 去掉成对双引号
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s = s[1..s.len() - 1].to_string();
    }
    s = s.trim().to_string();

    // 去掉 \\?\ 前缀
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        s = stripped.to_string();
    }

    // 正斜杠统一为反斜杠
    s = s.replace('/', r"\");

    // 去掉尾部多余的 `\`，但保留盘符根目录（如 `c:\`）
    while s.len() > 3 && s.ends_with('\\') {
        s.truncate(s.len() - 1);
    }

    s.to_lowercase()
}

/// 判定 `exe_dir` 是否属于安装版：
/// 1. 目录中存在 `uninstall.exe`；或
/// 2. `exe_dir` 等于或严格位于 `program_files` 中任一目录之下（带路径边界校验）。
fn is_installed_edition_in_dir(exe_dir: &Path, program_files: &[String]) -> bool {
    if exe_dir.join("uninstall.exe").is_file() {
        return true;
    }

    let normalized_exe = normalize_win_path(&exe_dir.to_string_lossy());
    if normalized_exe.is_empty() {
        return false;
    }

    for pf in program_files {
        let normalized_pf = normalize_win_path(pf);
        if normalized_pf.is_empty() {
            continue;
        }
        if normalized_exe == normalized_pf {
            return true;
        }
        // 边界匹配：`c:\program files\prompt booster` 匹配 `c:\program files`，
        // 但 `c:\program filesfoo` 不匹配
        let pf_with_sep = if normalized_pf.ends_with('\\') {
            normalized_pf.clone()
        } else {
            format!("{}\\", normalized_pf)
        };
        if normalized_exe.starts_with(&pf_with_sep) {
            return true;
        }
    }

    false
}

/// 当前运行环境是否为安装版
fn is_installed_edition() -> bool {
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(_) => return false,
    };
    let exe_dir = match exe.parent() {
        Some(d) => d.to_path_buf(),
        None => return false,
    };

    let mut program_files: Vec<String> = Vec::new();
    if let Ok(v) = std::env::var("ProgramFiles") {
        if !v.trim().is_empty() {
            program_files.push(v);
        }
    }
    if let Ok(v) = std::env::var("ProgramFiles(x86)") {
        if !v.trim().is_empty() {
            program_files.push(v);
        }
    }

    is_installed_edition_in_dir(&exe_dir, &program_files)
}

/// 当前 exe 的完整路径（带引号，去掉 `\\?\` 前缀），用于写入注册表 Run 键
fn current_exe_command() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("获取当前 exe 路径失败: {}", e))?;
    let raw = exe.to_string_lossy().to_string();
    let cleaned = raw
        .strip_prefix(r"\\?\")
        .map(|s| s.to_string())
        .unwrap_or(raw);
    Ok(format!("\"{}\"", cleaned))
}

/// 读取开机自启状态（仅安装版支持）
pub fn get_autostart_status() -> super::AutostartStatus {
    if !is_installed_edition() {
        return super::AutostartStatus {
            supported: false,
            enabled: false,
        };
    }

    let enabled = (|| -> Result<bool, String> {
        let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        let run_key = hkcu
            .open_subkey(RUN_KEY_PATH)
            .map_err(|e| format!("打开注册表 Run 键失败: {}", e))?;
        let stored: String = run_key
            .get_value(AUTOSTART_VALUE_NAME)
            .map_err(|e| format!("读取开机自启值失败: {}", e))?;
        let exe_cmd = current_exe_command()?;
        Ok(normalize_win_path(&stored) == normalize_win_path(&exe_cmd))
    })()
    .unwrap_or(false);

    super::AutostartStatus {
        supported: true,
        enabled,
    }
}

/// 设置开机自启（仅安装版支持）
pub fn set_autostart(enabled: bool) -> Result<super::AutostartStatus, String> {
    if !is_installed_edition() {
        return Err("仅安装版支持开机自启设置".to_string());
    }

    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);

    if enabled {
        let (run_key, _) = hkcu
            .create_subkey(RUN_KEY_PATH)
            .map_err(|e| format!("创建注册表 Run 键失败: {}", e))?;
        let exe_cmd = current_exe_command()?;
        run_key
            .set_value(AUTOSTART_VALUE_NAME, &exe_cmd)
            .map_err(|e| format!("写入开机自启值失败: {}", e))?;
    } else {
        // 子键不存在时直接视为已处于关闭状态
        let run_key = match hkcu.open_subkey_with_flags(RUN_KEY_PATH, winreg::enums::KEY_WRITE) {
            Ok(k) => k,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(super::AutostartStatus {
                    supported: true,
                    enabled: false,
                });
            }
            Err(e) => return Err(format!("打开注册表 Run 键失败: {}", e)),
        };
        match run_key.delete_value(AUTOSTART_VALUE_NAME) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("删除开机自启值失败: {}", e)),
        }
    }

    Ok(get_autostart_status())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// 在系统临时目录下创建唯一的测试目录（测试结束自行清理）
    fn temp_test_dir(name: &str) -> PathBuf {
        let unique = format!(
            "prompt_booster_test_{}_{}",
            std::process::id(),
            name
        );
        let dir = std::env::temp_dir().join(unique);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("创建临时目录失败");
        dir
    }

    #[test]
    fn test_normalize_win_path_quotes() {
        assert_eq!(
            normalize_win_path(r#""C:\Program Files\Prompt Booster\app.exe""#),
            r#"c:\program files\prompt booster\app.exe"#
        );
    }

    #[test]
    fn test_normalize_win_path_unc_prefix() {
        assert_eq!(
            normalize_win_path(r"\\?\C:\Apps\App.exe"),
            r#"c:\apps\app.exe"#
        );
    }

    #[test]
    fn test_normalize_win_path_forward_slashes() {
        assert_eq!(
            normalize_win_path("C:/Apps/Sub/App.exe"),
            r#"c:\apps\sub\app.exe"#
        );
    }

    #[test]
    fn test_normalize_win_path_case_and_trailing_slash() {
        assert_eq!(
            normalize_win_path(r"C:\APPS\Sub\"),
            r#"c:\apps\sub"#
        );
        // 盘符根目录的尾部 `\` 保留
        assert_eq!(normalize_win_path(r"C:\"), r#"c:\"#);
        assert_eq!(normalize_win_path(r#"  "C:\A\" "#), r#"c:\a"#);
    }

    #[test]
    fn test_installed_dir_with_uninstall_exe() {
        let dir = temp_test_dir("uninstall");
        fs::write(dir.join("uninstall.exe"), b"stub").expect("写入测试文件失败");
        let result = is_installed_edition_in_dir(&dir, &[]);
        let _ = fs::remove_dir_all(&dir);
        assert!(result);
    }

    #[test]
    fn test_plain_temp_dir_not_installed() {
        let dir = temp_test_dir("plain");
        let pf = vec!["C:\\some\\other\\dir".to_string()];
        let result = is_installed_edition_in_dir(&dir, &pf);
        let _ = fs::remove_dir_all(&dir);
        assert!(!result);
    }

    #[test]
    fn test_program_files_subdir_installed() {
        let root = temp_test_dir("pf_root");
        let pf_dir = root.join("Program Files");
        let app_dir = pf_dir.join("MyApp");
        fs::create_dir_all(&app_dir).expect("创建测试目录失败");
        let program_files = vec![pf_dir.to_string_lossy().to_string()];
        let result = is_installed_edition_in_dir(&app_dir, &program_files);
        let _ = fs::remove_dir_all(&root);
        assert!(result);
    }

    #[test]
    fn test_program_files_prefix_boundary_not_installed() {
        let root = temp_test_dir("pf_foo_root");
        // ProgramFilesFoo 与 Program Files 仅前缀相似，不应误判
        let pf_foo_dir = root.join("Program FilesFoo");
        let app_dir = pf_foo_dir.join("MyApp");
        fs::create_dir_all(&app_dir).expect("创建测试目录失败");
        let program_files = vec![root.join("Program Files").to_string_lossy().to_string()];
        let result = is_installed_edition_in_dir(&app_dir, &program_files);
        let _ = fs::remove_dir_all(&root);
        assert!(!result);
    }
}
