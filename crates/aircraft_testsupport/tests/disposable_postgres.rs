//! The disposable `PostgreSQL` harness leaves nothing behind.
//!
//! `postgres:16-alpine` declares `/var/lib/postgresql/data` as a volume, so
//! every container the harness starts gets an anonymous data volume. Removing
//! the container without also removing that volume leaks it, and a suite that
//! starts dozens of containers per run fills the Docker host's disk.

use std::process::Command;
use std::time::Duration;

use aircraft_testsupport::{TestResult, start_postgres};

/// The id of the running container that publishes `database_url`'s host port.
/// The port is unique to one container while it runs.
fn container_publishing(database_url: &str) -> TestResult<String> {
  let port = database_url
    .rsplit_once(':')
    .and_then(|(_, rest)| rest.split('/').next())
    .ok_or_else(|| std::io::Error::other(format!("no port in {database_url}")))?;
  let output = Command::new("docker")
    .args(["ps", "--quiet", "--no-trunc", "--filter", &format!("publish={port}")])
    .output()?;
  let id = String::from_utf8(output.stdout)?.trim().to_owned();
  if !output.status.success() || id.is_empty() || id.contains('\n') {
    return Err(
      std::io::Error::other(format!("expected one container on port {port}, found {id:?}")).into(),
    );
  }
  Ok(id)
}

/// Names of the Docker volumes mounted into `container_id`.
fn volumes_of(container_id: &str) -> TestResult<Vec<String>> {
  let output = Command::new("docker")
    .args([
      "inspect",
      "--format",
      "{{range .Mounts}}{{if eq .Type \"volume\"}}{{.Name}} {{end}}{{end}}",
      container_id,
    ])
    .output()?;
  if !output.status.success() {
    return Err(std::io::Error::other("docker inspect failed").into());
  }
  Ok(String::from_utf8(output.stdout)?.split_whitespace().map(str::to_owned).collect())
}

fn volume_exists(name: &str) -> TestResult<bool> {
  Ok(Command::new("docker").args(["volume", "inspect", name]).output()?.status.success())
}

/// The first assertion is the anti-vacuity guard: without a data volume to
/// clean up, the absence check after `drop` would pass for any teardown.
#[tokio::test]
async fn dropping_the_postgres_guard_also_removes_its_data_volume() -> TestResult {
  let (container, pool) = start_postgres(1, Duration::from_secs(5)).await?;
  pool.close().await;
  let volumes = volumes_of(&container_publishing(&container.database_url)?)?;
  assert!(!volumes.is_empty(), "postgres:16-alpine should mount an anonymous data volume");

  drop(container);

  for volume in &volumes {
    assert!(!volume_exists(volume)?, "data volume {volume} outlived its container");
  }
  Ok(())
}
