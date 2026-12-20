//! `cargo deb`: runs `cargo dist` if its binaries are out of date, then
//! packs each binary into a .deb for Debian / Ubuntu.

use std::fs;
use std::path::Path;

use flate2::Compression;
use flate2::write::GzEncoder;

use crate::Result;
use crate::dist::{DIST_DIR, DIST_TARGETS, dist_binary, dist_if_stale};
use crate::package::{
    BINARY, PACKAGE_RELEASE, Package, append_files, min_glibc, package_files, target_arch,
    unix_time,
};

// Runtime libraries: the binary links the first ones and loads Vulkan and Wayland at runtime.
const DEB_DEPENDS: [&str; 7] = [
    "libfontconfig1",
    "libgcc-s1",
    "libvulkan1",
    "libwayland-client0",
    "libxcb1",
    "libxkbcommon-x11-0",
    "libxkbcommon0",
];

// Debian policy 11.8.3: a terminal that supports `-e` and `-T` registers as x-terminal-emulator
// with priority 20.
const POSTINST: &str = "\
#!/bin/sh
set -e
if [ \"$1\" = configure ]; then
    update-alternatives --install /usr/bin/x-terminal-emulator x-terminal-emulator \\
        /usr/bin/pretty 20
fi
";
const PRERM: &str = "\
#!/bin/sh
set -e
if [ \"$1\" = remove ] || [ \"$1\" = deconfigure ]; then
    update-alternatives --remove x-terminal-emulator /usr/bin/pretty
fi
";

/// Machine-readable `copyright` file. Debian ships the GPL text in /usr/share/common-licenses,
/// so the file points there instead of repeating it.
fn copyright(package: &Package) -> Result<String> {
    let (license, common) = match package.license.as_str() {
        "GPL-3.0-or-later" => ("GPL-3+", "GPL-3"),
        other => return Err(format!("{other}: no Debian copyright text").into()),
    };
    Ok(format!(
        "Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/\n\
         Upstream-Name: {BINARY}\n\
         \n\
         Files: *\n\
         Copyright: {}\n\
         License: {license}\n \
         On Debian systems, the complete text of the license can be found in\n \
         /usr/share/common-licenses/{common}.\n",
        package.authors.join("\n "),
    ))
}

fn tar_gz(files: &[(String, Vec<u8>, u32)], dirs: bool, mtime: u64) -> Result<Vec<u8>> {
    let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::best()));
    append_files(&mut tar, files, dirs, mtime)?;
    Ok(tar.into_inner()?.finish()?)
}

fn deb_arch(target: &str) -> Result<&'static str> {
    match target_arch(target) {
        "aarch64" => Ok("arm64"),
        "x86_64" => Ok("amd64"),
        _ => Err(format!("{target}: no Debian architecture").into()),
    }
}

pub fn build(root: &Path, package: &Package) -> Result<()> {
    dist_if_stale(root, package)?;
    let name = BINARY;
    let version = &package.version;
    let mtime = unix_time(root)?;
    for target in DIST_TARGETS {
        let arch = deb_arch(target)?;
        let glibc = min_glibc(&dist_binary(root, package, target))?;
        let mut files = package_files(root, package, target)?;
        files.push((
            format!("usr/share/doc/{name}/copyright"),
            copyright(package)?.into_bytes(),
            0o644,
        ));
        let installed_kib = files.iter().map(|(_, data, _)| data.len()).sum::<usize>() / 1024 + 1;
        let control = format!(
            "Package: {name}\n\
             Version: {version}-{PACKAGE_RELEASE}\n\
             Architecture: {arch}\n\
             Maintainer: {}\n\
             Installed-Size: {installed_kib}\n\
             Depends: libc6 (>= {glibc}), {}\n\
             Provides: x-terminal-emulator\n\
             Section: x11\n\
             Priority: optional\n\
             Description: {}\n",
            package.maintainer()?,
            DEB_DEPENDS.join(", "),
            package.description,
        );
        let control = tar_gz(
            &[
                ("control".into(), control.into_bytes(), 0o644),
                ("postinst".into(), POSTINST.into(), 0o755),
                ("prerm".into(), PRERM.into(), 0o755),
            ],
            false,
            mtime,
        )?;
        let data = tar_gz(&files, true, mtime)?;

        let out = root
            .join(DIST_DIR)
            .join(format!("{name}_{version}-{PACKAGE_RELEASE}_{arch}.deb"));
        // dpkg requires these three members in this order.
        let mut archive = ar::Builder::new(fs::File::create(&out)?);
        let members: [(&str, &[u8]); 3] = [
            ("debian-binary", b"2.0\n"),
            ("control.tar.gz", &control),
            ("data.tar.gz", &data),
        ];
        for (member, contents) in members {
            let mut header = ar::Header::new(member.into(), contents.len() as u64);
            header.set_mode(0o100644);
            header.set_mtime(mtime);
            archive.append(&header, contents)?;
        }
        println!("{} ready", out.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deb_arch_maps_rust_targets() {
        assert_eq!(deb_arch("x86_64-unknown-linux-gnu").unwrap(), "amd64");
        assert_eq!(deb_arch("aarch64-unknown-linux-gnu").unwrap(), "arm64");
        assert!(deb_arch("riscv64gc-unknown-linux-gnu").is_err());
        for target in DIST_TARGETS {
            assert!(deb_arch(target).is_ok());
        }
    }
}
