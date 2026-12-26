use super::*;
use clap::CommandFactory;

fn parse(args: &[&str]) -> Cli {
    Cli::try_parse_from(std::iter::once("oriondocs").chain(args.iter().copied())).expect("不该报错")
}

fn fail(args: &[&str]) -> String {
    Cli::try_parse_from(std::iter::once("oriondocs").chain(args.iter().copied()))
        .expect_err("本该报错")
        .to_string()
}

#[test]
fn the_command_definition_is_valid() {
    Cli::command().debug_assert();
}

#[test]
fn no_subcommand_prints_the_help() {
    let cli = Cli::try_parse_from(["oriondocs"]).expect_err("本该报「缺子命令」");
    assert_eq!(
        cli.kind(),
        clap::error::ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
    );
}

#[test]
fn an_unknown_subcommand_is_refused_by_name() {
    let message = fail(&["buidl"]);
    assert!(message.contains("buidl"), "{message}");
}

#[test]
fn the_global_flags_work_on_either_side() {
    assert!(parse(&["-d", "build"]).debug);
    assert!(parse(&["build", "-d"]).debug);
    assert!(parse(&["--debug", "init"]).debug);
    assert!(!parse(&["init"]).debug);
}

#[test]
fn the_workdir_flag_lands_on_either_side_of_the_subcommand() {
    use std::path::Path;

    for args in [vec!["-C", "某处", "build"], vec!["build", "--dir", "某处"]] {
        let cli = parse(&args);
        assert_eq!(cli.workdir.as_deref(), Some(Path::new("某处")), "{args:?}");
    }
    assert!(parse(&["build"]).workdir.is_none());

    let help = Cli::command().render_long_help().to_string();
    assert!(help.contains("-C"), "帮助里少了 -C：\n{help}");
}

#[test]
fn new_needs_a_page_name() {
    assert!(fail(&["new"]).contains("页名"));
    match parse(&["new", "指南/入门"]).command {
        Command::New(new) => assert_eq!(new.name, "指南/入门"),
        other => panic!("要的是 new，给的是 {other:?}"),
    }
}

#[test]
fn build_is_forgiving_by_default() {
    match parse(&["build"]).command {
        Command::Build(build) => {
            assert!(!build.clean);
            assert!(!build.strict);
            assert!(!build.builtin);
        }
        other => panic!("要的是 build，给的是 {other:?}"),
    }

    match parse(&["build", "--builtin"]).command {
        Command::Build(build) => assert!(build.builtin),
        other => panic!("要的是 build，给的是 {other:?}"),
    }
}

#[test]
fn serve_has_a_port_and_an_address() {
    let serve = match parse(&["serve"]).command {
        Command::Serve(serve) => serve,
        other => panic!("要的是 serve，给的是 {other:?}"),
    };
    assert_eq!(serve.port, 8888);
    assert_eq!(serve.host, "127.0.0.1");
    assert!(!serve.builtin);

    let serve = match parse(&["serve", "-p", "0", "--host", "0.0.0.0"]).command {
        Command::Serve(serve) => serve,
        other => panic!("要的是 serve，给的是 {other:?}"),
    };
    assert_eq!(serve.port, 0);
    assert_eq!(serve.host, "0.0.0.0");

    match parse(&["serve", "--builtin"]).command {
        Command::Serve(serve) => assert!(serve.builtin),
        other => panic!("要的是 serve，给的是 {other:?}"),
    }
}

#[test]
fn the_help_lists_every_subcommand() {
    let help = Cli::command().render_long_help().to_string();
    for name in ["init", "new", "build", "serve", "repair"] {
        assert!(help.contains(name), "帮助里少了 {name}：\n{help}");
    }
}

#[test]
fn repair_takes_no_arguments() {
    match parse(&["repair"]).command {
        Command::Repair(_) => {}
        other => panic!("要的是 repair，给的是 {other:?}"),
    }
    assert!(
        fail(&["repair", "多余"]).contains("unexpected")
            || fail(&["repair", "多余"]).contains("错误")
    );
}

#[test]
fn the_help_note_is_in_the_help_text() {
    let help = Cli::command().render_long_help().to_string();
    assert!(help.contains("::note"), "{help}");
    assert!(help.contains("缩进"), "{help}");
}

#[test]
fn the_help_is_chinese_throughout() {
    let help = Cli::command().render_long_help().to_string();
    for english in [
        "Usage:",
        "Options:",
        "Arguments:",
        "Commands:",
        "Print help",
        "Print version",
    ] {
        assert!(!help.contains(english), "帮助里混进了 {english}：\n{help}");
    }
    assert!(help.contains("用法："), "{help}");
    assert!(help.contains("显示帮助"), "{help}");
}
