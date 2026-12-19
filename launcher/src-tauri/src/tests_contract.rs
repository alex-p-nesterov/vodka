use super::*;
use config::GAME_EXE;
#[cfg(windows)]
use config::Paths;
use serde_json::{Value, json, to_value};
use std::{env, process::Command};

// Another test can fork while fs::copy still has the fixture open for writing.
// On Linux ETXTBSY lasts only until that unrelated child reaches exec. Retry
// just the failed spawn, never a test that actually started.
pub(crate) fn start_fixture<T>(mut start: impl FnMut() -> std::io::Result<T>) -> T {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        match start() {
            Err(error) if cfg!(target_os = "linux")
                && error.kind() == std::io::ErrorKind::ExecutableFileBusy
                && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            result => return result.unwrap(),
        }
    }
}

// Config discovery reads current_exe, cwd and environment. Run just this test
// beside fixture files so parallel tests never see a modified environment.
pub(crate) fn isolated(setup: impl FnOnce(&mut Command, &Path), check: impl FnOnce(&Path)) {
    const FIXTURE: &str = "VODKA_LAUNCHER_CONTRACT_FIXTURE";
    if let Some(root) = env::var_os(FIXTURE) {
        let root = PathBuf::from(root);
        assert_eq!(
            env::current_exe().unwrap(),
            root.join("install/launcher.exe")
        );
        check(&root);
        return;
    }

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("install")).unwrap();
    fs::create_dir(root.join("work")).unwrap();
    let exe = root.join("install/launcher.exe");
    fs::copy(env::current_exe().unwrap(), &exe).unwrap();
    let mut child = Command::new(exe);
    child.current_dir(root.join("work")).env(FIXTURE, root);
    for (key, _) in env::vars_os() {
        if key
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("LARP_")
        {
            child.env_remove(key);
        }
    }
    setup(&mut child, root);
    child.args(["--exact", std::thread::current().name().unwrap()]);
    let output = start_fixture(|| child.output());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
#[cfg(windows)]
fn empty_config_has_the_windows_wire_defaults() {
    let defaults: serde_json::Value = serde_json::from_str(
        r#"{
        "activeProfile": "Default", "profiles": {},
        "language": "auto",
        "rememberWindowState": true,
        "theme": {"preset": "ember", "colors": {}},
        "paths": {
            "gameDir": "", "larpExe": "", "dataDir": "", "cacheDir": "",
            "bindings": "", "shaderReplace": "", "modsDir": ""
        },
        "launch": {
            "console": "series-s", "resolution": "default", "skipIntro": true,
            "streamBudget": null, "cardBudget": null, "keptMipsMb": null,
            "ultimateEdition": false, "viceCityPack": false,
            "dlssPreset": "default", "dlssInt8": "off", "rt": "hardware", "mipBias": null,
            "subrenderWorkers": 0, "lazyPipelines": false, "prepareMode": "full",
            "perfOverlay": false, "hidePipelineBanner": false, "autoMinimize": true, "autoRuntimes": true,
            "gameLanguage": "auto", "ultrawide": false, "disableNativeMods": false,
            "allowTearing": true, "vsync": false, "asyncCompute": true,
            "weatherFix": false, "rainFix": false, "gpuCrashDiagnostics": false,
            "dsInput": "auto", "dsTriggers": true, "dsTriggerStrength": "strong",
            "dsLightbar": "dynamic", "dsHaptics": true, "dstorageCacheGb": null,
            "steamController": false, "steamGripRumble": true, "steamGripRumbleIntensity": 100,
            "steamGyroDeadzone": 0.025, "steamGyroEnabled": true,
            "steamGyroInvertX": false, "steamGyroInvertY": false, "steamGyroLeftGrip": false,
            "steamGyroLeftStick": false, "steamGyroRightGrip": false, "steamGyroRightPad": true,
            "steamGyroRightStick": true, "steamGyroSensitivity": 5.0,
            "steamHapticIntensity": 50, "steamHaptics": false, "steamLeftAlgorithm": "hybrid",
            "steamLeftDeadzone": 0.1, "steamLeftEnabled": true,
            "steamLeftMode": "dpad", "steamLeftSensitivity": 1.0,
            "steamPaddleLeftBottom": "none", "steamPaddleLeftTop": "none",
            "steamPaddleRightBottom": "none", "steamPaddleRightTop": "none",
            "steamRightEnabled": true, "steamRightSensitivity": 1400.0, "steamShakeAction": "none",
            "useMfgUnlocker": true, "mfgUnlocker": ""
        }
    }"#,
    )
    .unwrap();
    // Compare the JSON wire representation, not serde_json::Value's direct
    // f32 conversion, which can retain the exact binary float on Windows.
    let wire = |config: Config| {
        serde_json::from_slice::<Value>(&serde_json::to_vec(&config).unwrap()).unwrap()
    };
    assert_eq!(wire(Config::default()), defaults);
    assert_eq!(wire(serde_json::from_str::<Config>("{}").unwrap()), defaults);
}

#[cfg(windows)]
#[test]
fn initial_paths_distinguish_working_directory_portable_and_base() {
    isolated(
        |_, _| {},
        |root| {
            let base = root.join("app config");
            let install = root.join("install");
            let game = root.join("work");
            let initial = || Config::load(&base).unwrap().paths;
            assert_eq!(
                initial(),
                Paths {
                    data_dir: base.join("data"),
                    cache_dir: base.join("cache"),
                    ..Paths::default()
                }
            );

            fs::write(install.join("vodka-portable.txt"), "").unwrap();
            assert!(portable_directory(&install));
            assert!(!use_legacy_directory(&install, false));
            fs::create_dir(install.join("cache")).unwrap();
            fs::create_dir(install.join("data")).unwrap();
            fs::write(install.join("vodka.exe"), "").unwrap();
            fs::write(install.join(GAME_EXE), "").unwrap();
            assert_eq!(initial().game_dir, install);
            assert_eq!(initial().data_dir, install.join("data"));

            fs::write(game.join(GAME_EXE), "").unwrap();
            fs::write(game.join("bindings.ini"), "").unwrap();
            fs::write(game.join("vodka.exe"), "").unwrap();
            fs::create_dir(game.join("data")).unwrap();
            fs::create_dir(game.join("cache")).unwrap();
            assert_eq!(
                initial(),
                Paths {
                    game_dir: game.clone(),
                    larp_exe: install.join("vodka.exe"),
                    bindings: game.join("bindings.ini"),
                    data_dir: game.join("data"),
                    cache_dir: install.join("cache"),
                    ..Paths::default()
                }
            );
            assert!(!base.exists());
        },
    );
}

#[cfg(windows)]
#[test]
fn initial_environment_beats_discovery_but_saved_paths_win_on_reload() {
    isolated(
        |child, root| {
            for (key, dir) in [
                ("LARP_GAME_DIR", "game"),
                ("LARP_DATA_DIR", "profile"),
                ("LARP_CACHE_DIR", "warm cache"),
                ("LARP_MNK_BINDINGS", "keys.ini"),
                ("LARP_SHADER_REPLACE", "pack"),
            ] {
                child.env(key, root.join(dir));