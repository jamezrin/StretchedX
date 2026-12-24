use std::{
    io::Read,
    process::{Command, Stdio},
};

use stretchedx_lib::process::{ExecutableCaseSensitivity, ProcessSource, SystemProcessSource};

// Longer than the 15 characters Linux keeps in a process's short name.
const PROGRAM: &str = "stretchedx-watched-program.exe";

#[tokio::test]
async fn a_program_is_listed_by_its_file_name_only_while_it_runs() {
    let source = SystemProcessSource::default();
    let watched = async || {
        source
            .snapshot()
            .await
            .unwrap()
            .matching_process_ids([PROGRAM], ExecutableCaseSensitivity::platform_default())
            .into_iter()
            .collect::<Vec<u32>>()
    };
    assert!(watched().await.is_empty());

    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join(PROGRAM);
    std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
    let mut child = Command::new(&program)
        .args(["--ignored", "--exact", "runs_until_its_input_closes"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    assert_eq!(watched().await, [child.id()]);

    drop(child.stdin.take());
    child.wait().unwrap();
    assert!(watched().await.is_empty());
}

#[test]
#[ignore = "started as a separate program by the test above"]
fn runs_until_its_input_closes() {
    std::io::stdin().read_to_end(&mut Vec::new()).unwrap();
}
