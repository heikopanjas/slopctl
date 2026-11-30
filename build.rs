#![allow(clippy::bool_comparison)]

use std::{
    env, fs,
    path::{Path, PathBuf}
};

#[path = "src/cli.rs"] mod cli;

/// Generates the man pages (`slopctl.1` plus one page per subcommand) into `$OUT_DIR/man`
///
/// The release workflow ships them in the Linux and macOS archives. They are generated in
/// every profile, so the coverage build runs every line of this script.
fn main()
{
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=src/cli.rs");
    println!("cargo::rerun-if-changed=Cargo.toml");

    let man_dir = PathBuf::from(env::var("OUT_DIR").expect("cargo sets OUT_DIR for build scripts")).join("man");
    fs::create_dir_all(&man_dir).expect("create the man page directory");

    let cmd = cli::Cli::command();
    write_man_page(&man_dir.join("slopctl.1"), cmd.clone());
    for subcommand in cmd.get_subcommands()
    {
        let name = format!("slopctl-{}", subcommand.get_name());
        let path = man_dir.join(format!("{}.1", name));
        // clap stores command names as `&'static str`; the build script exits right after.
        write_man_page(&path, subcommand.clone().name(&*name.leak()));
    }
}

/// Renders one command's man page to `path`
fn write_man_page(path: &Path, cmd: clap::Command)
{
    let mut buffer: Vec<u8> = Vec::new();
    clap_mangen::Man::new(cmd).render(&mut buffer).expect("render a man page");
    fs::write(path, buffer).expect("write a man page");
}
