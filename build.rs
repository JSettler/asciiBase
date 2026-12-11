use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let manifest_path = out_dir.join("asciiBase.manifest");
    let rc_path = out_dir.join("asciiBase.rc");
    let obj_path = out_dir.join("asciiBase_res.o");

    let manifest = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity
    version="0.2.0.0"
    processorArchitecture="amd64"
    name="asciiBase.ColonySurvival"
    type="win32"/>
  <description>asciiBase - 2D Unicode Sci-Fi Colony Survival Game</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
      <supportedOS Id="{1f676c76-80e1-4239-95bb-83d0f6d0da78}"/>
      <supportedOS Id="{4a2f28e3-53b9-4441-ba9c-d69d4a4a6e38}"/>
      <supportedOS Id="{35138b9a-5d96-4fbd-8e2d-a2440225f93a}"/>
      <supportedOS Id="{e2011457-1546-43c5-a5fe-008deee3d3f0}"/>
    </application>
  </compatibility>
</assembly>
"#;

    let rc = r#"1 24 "asciiBase.manifest"

1 VERSIONINFO
FILEVERSION 0,2,0,0
PRODUCTVERSION 0,2,0,0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "CompanyName", "asciiBase Project"
            VALUE "FileDescription", "asciiBase - 2D Unicode Sci-Fi Colony Survival Game"
            VALUE "FileVersion", "0.2.0.0"
            VALUE "InternalName", "asciiBase"
            VALUE "LegalCopyright", "Copyright (c) asciiBase Project"
            VALUE "OriginalFilename", "asciiBase.exe"
            VALUE "ProductName", "asciiBase"
            VALUE "ProductVersion", "0.2.0.0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#;

    fs::write(&manifest_path, manifest).expect("Failed to write Windows manifest");
    fs::write(&rc_path, rc).expect("Failed to write Windows resource script");

    let windres_candidates = ["x86_64-w64-mingw32-windres", "windres"];
    let mut compiled = false;

    for tool in windres_candidates {
        let status = Command::new(tool)
            .current_dir(&out_dir)
            .args(["-i", "asciiBase.rc", "-o", "asciiBase_res.o", "-O", "coff"])
            .status();

        if let Ok(st) = status {
            if st.success() {
                println!("cargo:rustc-link-arg={}", obj_path.display());
                compiled = true;
                break;
            }
        }
    }

    if !compiled {
        println!(
            "cargo:warning=windres not found; Windows PE manifest/version metadata was not embedded"
        );
    }
}

