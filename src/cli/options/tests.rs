use super::*;
use clap::CommandFactory;

fn parse(args: &[&str]) -> Cli {
    Cli::try_parse_from(std::iter::once("oriondocs").chain(args.iter().copied()))
        .expect("should not error")
}

fn fail(args: &[&str]) -> String {
    Cli::try_parse_from(std::iter::once("oriondocs").chain(args.iter().copied()))
        .expect_err("should error")
        .to_string()
}

#[test]
fn the_command_definition_is_valid() {
    Cli::command().debug_assert();
}

#[test]
fn no_subcommand_prints_the_help() {
    let cli = Cli::try_parse_from(["oriondocs"]).expect_err("should report a missing subcommand");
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

    for args in [
        vec!["-C", "somewhere", "build"],
        vec!["build", "--dir", "somewhere"],
    ] {
        let cli = parse(&args);
        assert_eq!(
            cli.workdir.as_deref(),
            Some(Path::new("somewhere")),
            "{args:?}"
        );
    }
    assert!(parse(&["build"]).workdir.is_none());

    let help = Cli::command().render_long_help().to_string();
    assert!(help.contains("-C"), "help is missing -C:\n{help}");
}

#[test]
fn new_needs_a_page_name() {
    assert!(fail(&["new"]).contains("PAGE"));
    match parse(&["new", "guide/getting-started"]).command {
        Command::New(new) => assert_eq!(new.name, "guide/getting-started"),
        other => panic!("expected new, got {other:?}"),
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
        other => panic!("expected build, got {other:?}"),
    }

    match parse(&["build", "--builtin"]).command {
        Command::Build(build) => assert!(build.builtin),
        other => panic!("expected build, got {other:?}"),
    }
}

#[test]
fn serve_has_a_port_and_an_address() {
    let serve = match parse(&["serve"]).command {
        Command::Serve(serve) => serve,
        other => panic!("expected serve, got {other:?}"),
    };
    assert_eq!(serve.port, 8888);
    assert_eq!(serve.host, "127.0.0.1");
    assert!(!serve.builtin);

    let serve = match parse(&["serve", "-p", "0", "--host", "0.0.0.0"]).command {
        Command::Serve(serve) => serve,
        other => panic!("expected serve, got {other:?}"),
    };
    assert_eq!(serve.port, 0);
    assert_eq!(serve.host, "0.0.0.0");

    match parse(&["serve", "--builtin"]).command {
        Command::Serve(serve) => assert!(serve.builtin),
        other => panic!("expected serve, got {other:?}"),
    }
}

#[test]
fn the_help_lists_every_subcommand() {
    let help = Cli::command().render_long_help().to_string();
    for name in ["init", "new", "build", "serve", "repair"] {
        assert!(help.contains(name), "help is missing {name}:\n{help}");
    }
}

#[test]
fn repair_takes_no_arguments() {
    match parse(&["repair"]).command {
        Command::Repair(_) => {}
        other => panic!("expected repair, got {other:?}"),
    }
    assert!(
        fail(&["repair", "extra"]).contains("unexpected")
            || fail(&["repair", "extra"]).contains("error")
    );
}

#[test]
fn the_help_note_is_in_the_help_text() {
    let help = Cli::command().render_long_help().to_string();
    assert!(help.contains("::note"), "{help}");
    assert!(help.contains("indentation"), "{help}");
}

#[test]
fn the_help_is_english_throughout() {
    let help = Cli::command().render_long_help().to_string();
    assert!(help.is_ascii(), "help contains non-ASCII text:\n{help}");
    assert!(help.contains("Usage:"), "{help}");
    assert!(help.contains("Commands:"), "{help}");
    assert!(help.contains("Show help"), "{help}");
}
