use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};

use crate::config::rt::RtcBuild;
use crate::pipelines::ATTR_HREF;
use crate::pipelines::copy_dir::*;

/// A fixture for setting up basic test config.
async fn setup_test_config() -> Result<(tempfile::TempDir, Arc<RtcBuild>, PathBuf)> {
    let tmpdir = tempfile::tempdir().context("error building tempdir for test")?;
    let cfg = Arc::new(RtcBuild::new_test(tmpdir.path()).await?);
    let asset_dir = tmpdir.path().join("test_dir");
    tokio::fs::create_dir_all(&asset_dir)
        .await
        .context("error creating test dir")?;
    let asset_file = asset_dir.join("test_file");
    tokio::fs::write(&asset_file, b"abc123")
        .await
        .context("error writing test file contents")?;
    Ok((tmpdir, cfg, asset_dir))
}

#[tokio::test]
async fn err_new_missing_href() -> Result<()> {
    // Assemble.
    let (tmpdir, cfg, _) = setup_test_config().await?;

    // Action.
    let res = CopyDir::new(cfg, Arc::new(tmpdir.keep()), Default::default(), 0).await;

    // Assert.
    anyhow::ensure!(
        res.is_err(),
        "unexpected success while constructing CopyDir pipeline, expected error on missing `href` \
         attr"
    );

    Ok(())
}

#[tokio::test]
async fn ok_new() -> Result<()> {
    // Assemble.
    let (tmpdir, cfg, _) = setup_test_config().await?;
    let mut attrs = HashMap::new();
    attrs.insert(ATTR_HREF.into(), "test_dir".into());

    // Action.
    let res = CopyDir::new(cfg, Arc::new(tmpdir.keep()), attrs, 0).await;

    // Assert.
    anyhow::ensure!(
        res.is_ok(),
        "unexpected failure while constructing CopyDir pipeline"
    );

    Ok(())
}

#[tokio::test]
async fn ok_run_basic_copy() -> Result<()> {
    // Assemble.
    let (tmpdir, cfg, asset_dir) = setup_test_config().await?;
    let copy_location_dir = cfg.staging_dist.join("test_dir");
    let mut attrs = HashMap::new();
    attrs.insert(ATTR_HREF.into(), "test_dir".into());
    let cmd = CopyDir::new(cfg, Arc::new(tmpdir.keep()), attrs, 0)
        .await
        .context("error constructing CopyDir pipeline")?;

    // Action.
    let _out = cmd
        .spawn()
        .await
        .context("unexpected task join error from pipeline")?
        .context("unexpected pipeline error")?;

    // Assert.
    let orig_file = tokio::fs::read_to_string(asset_dir.join("test_file"))
        .await
        .context("error reading original file")?;
    let copied_file = tokio::fs::read_to_string(copy_location_dir.join("test_file"))
        .await
        .context("error reading copied file")?;
    anyhow::ensure!(
        copy_location_dir.is_dir(),
        "expected '{}' to be a directory",
        copy_location_dir.display(),
    );
    anyhow::ensure!(
        orig_file == copied_file,
        "unexpected content after copy, expected '{}' == '{}'",
        orig_file,
        copied_file
    );

    Ok(())
}

#[tokio::test]
async fn ok_run_target_path_copy() -> Result<()> {
    // Assemble.
    let (tmpdir, cfg, asset_dir) = setup_test_config().await?;
    let copy_location_dir = cfg.staging_dist.join("not-test_dir");
    let mut attrs = HashMap::new();
    attrs.insert(ATTR_HREF.into(), "test_dir".into());
    attrs.insert("data-target-path".into(), "not-test_dir".into());
    let cmd = CopyDir::new(cfg, Arc::new(tmpdir.keep()), attrs, 0)
        .await
        .context("error constructing CopyDir pipeline")?;

    // Action.
    let _out = cmd
        .spawn()
        .await
        .context("unexpected task join error from pipeline")?
        .context("unexpected pipeline error")?;

    // Assert.
    let orig_file = tokio::fs::read_to_string(asset_dir.join("test_file"))
        .await
        .context("error reading original file")?;
    let copied_file = tokio::fs::read_to_string(copy_location_dir.join("test_file"))
        .await
        .context("error reading copied file")?;
    anyhow::ensure!(
        copy_location_dir.is_dir(),
        "expected '{}' to be a directory",
        copy_location_dir.display(),
    );
    anyhow::ensure!(
        orig_file == copied_file,
        "unexpected content after copy, expected '{}' == '{}'",
        orig_file,
        copied_file
    );

    Ok(())
}

/// Runs a copy-dir pipeline for `href`, relative to the test directory.
async fn run_copy_dir(tmpdir: &tempfile::TempDir, cfg: Arc<RtcBuild>, href: &str) -> Result<()> {
    let mut attrs = HashMap::new();
    attrs.insert(ATTR_HREF.into(), href.into());
    let cmd = CopyDir::new(cfg, Arc::new(tmpdir.path().to_path_buf()), attrs, 0)
        .await
        .context("error constructing CopyDir pipeline")?;
    cmd.spawn()
        .await
        .context("unexpected task join error from pipeline")?
        .map(|_| ())
}

#[cfg(unix)]
#[tokio::test]
async fn ok_run_symlinked_dir_keeps_link_name() -> Result<()> {
    // Assemble.
    let (tmpdir, cfg, asset_dir) = setup_test_config().await?;
    std::os::unix::fs::symlink(&asset_dir, tmpdir.path().join("linked"))?;
    let staging_dist = cfg.staging_dist.clone();

    // Action.
    run_copy_dir(&tmpdir, cfg, "linked").await?;

    // Assert.
    let copied_file = tokio::fs::read_to_string(staging_dist.join("linked/test_file"))
        .await
        .context("error reading copied file")?;
    anyhow::ensure!(
        copied_file == "abc123",
        "unexpected content '{copied_file}'"
    );

    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn ok_run_nested_symlinked_dir() -> Result<()> {
    // Assemble.
    let (tmpdir, cfg, asset_dir) = setup_test_config().await?;
    let shared = tmpdir.path().join("shared");
    tokio::fs::create_dir_all(shared.join("deep")).await?;
    tokio::fs::write(shared.join("deep/inner"), b"def456").await?;
    std::os::unix::fs::symlink(&shared, asset_dir.join("nested"))?;
    let staging_dist = cfg.staging_dist.clone();

    // Action.
    run_copy_dir(&tmpdir, cfg, "test_dir").await?;

    // Assert.
    let copied_file = tokio::fs::read_to_string(staging_dist.join("test_dir/nested/deep/inner"))
        .await
        .context("error reading copied file")?;
    anyhow::ensure!(
        copied_file == "def456",
        "unexpected content '{copied_file}'"
    );

    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn err_run_symlink_loop() -> Result<()> {
    // Assemble.
    let (tmpdir, cfg, asset_dir) = setup_test_config().await?;
    std::os::unix::fs::symlink(&asset_dir, asset_dir.join("loop"))?;

    // Action.
    let res = run_copy_dir(&tmpdir, cfg, "test_dir").await;

    // Assert.
    anyhow::ensure!(res.is_err(), "expected an error for a symlink loop");

    Ok(())
}
