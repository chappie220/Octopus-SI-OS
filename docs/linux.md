# Process isolation on Linux

Octopus's Linux backend uses AppArmor to enforce a process's declared read, write, execute,
network, local IPC and signal authority. The same launch path serves verifier
scripts, interface lives and tool processes. A missing platform service or a
refused profile stops the launch before the target executes. Full-host grants
and an explicitly disabled sandbox keep their declared behavior.

AppArmor retains pathname permissions across atomic file replacement. Exact
invocation paths remain exact: the publication protocol receives its own
directory and filename permissions without granting neighboring files. Before
exec, the native launcher creates only the required ancestor and publication
directories, as the ordinary user and without following symlinks. The resulting
profile grants directory reads and locks; creation never becomes permission to
delete or change an otherwise ungranted parent. Preparation failure may leave
the directories it already created, but never executes the target. Runtime
libraries, executable interpreters and operating-system resources are included
in the process's runtime closure.

## Build prerequisites

Linux workspace checks and the [terminal build](cli.md#build-and-open) require
Rust, Node.js 24 or newer, a C toolchain, pkg-config, and the OpenSSL, SQLite
and ALSA development headers. On Debian/Ubuntu:

```sh
sudo apt-get install build-essential pkg-config libssl-dev libsqlite3-dev libasound2-dev
```

On Alpine Linux (musl):

```sh
apk add build-base pkgconf openssl-dev sqlite-dev alsa-lib-dev libgcc libstdc++ git nodejs npm rust cargo
```

Because Alpine links system libraries (`openssl`, `sqlite`, `alsa-lib`) dynamically
against musl, set `RUSTFLAGS="-C target-feature=-crt-static"` when building Rust
binaries on Alpine (`aarch64-unknown-linux-musl` or `x86_64-unknown-linux-musl`).
Because upstream `rusty_v8` does not publish prebuilt musl archives, the V8-backed
`code_mode` engine fails closed on musl builds while all other runtime binaries,
process isolation, shells, and rooms build and run natively.

ALSA headers are needed by the audio capability built with the workspace and
CLI distribution, even when the runtime is used headlessly. These build
prerequisites are separate from the process-isolation service below.

## Install the platform component

The backend requires Linux 6.5 or later, AppArmor 4 or later, the AppArmor 4.0
policy ABI, cgroup v2, and either systemd or OpenRC. It has no
distribution-specific execution branch. The installation must provide
`/usr/sbin/apparmor_parser` or `/sbin/apparmor_parser`,
`/etc/apparmor.d/abi/4.0`, and an active AppArmor policy loader service
(`apparmor.service` on systemd, `apparmor` on OpenRC). On OpenRC, configure
unified cgroup v2 (`rc_cgroup_mode="unified"` in `/etc/rc.conf`). Enforced
launches are unavailable on systems without these prerequisites.

Install the distribution's AppArmor package as an administrator. For example:

- Debian/Ubuntu:
  ```sh
  sudo apt-get install apparmor
  ```
- Alpine Linux:
  ```sh
  apk add apparmor apparmor-utils
  rc-update add apparmor boot
  rc-service apparmor start
  ```

The Linux CLI runtime distribution includes the service as
`bin/octopus-linux-process-authority`. To build the service separately from source:

```sh
cargo build --locked --release -p octopus-linux-process-authority
```

Install it for the Unix account that will run Octopus, replacing `operator`
with that account's login:

```sh
sudo sh registry/worker_environment_kind/process_session/packages/octopus-linux-process-authority/install-linux.sh \
  "$PWD/target/release/octopus-linux-process-authority" operator
```

`install-linux.sh` detects systemd or OpenRC automatically. On OpenRC it installs
`/etc/init.d/octopus-process-authority` (using `supervise-daemon` with `fd:3`
readiness notification) and `/etc/conf.d/octopus-process-authority`, enables the
service in the `default` runlevel, and starts it.

Start a new login session so the account receives its `octopus-process` group.
Run Octopus as that account. The service does not start Octopus, execute tool
commands or change their Unix user. Its socket is available only to root and
members of that group. Group membership authorizes use of the platform service;
Octopus still forms every run's grant from its own declarations.

The service owns the profile compiler and a delegated cgroup subtree. Compiler
warnings are errors, including a rule the kernel cannot enforce. A launch retains
its preparation connection until attachment. The service checks kernel-reported
Unix credentials and a peer pidfd, the preparing process's identity and current
confinement. It briefly holds the single-threaded launcher in a ptrace stop while
attaching it to its cgroup, so the PID cannot be recycled during the attachment.
Attachment admits only the preparing process itself or its actual child. The
launcher applies the profile before executing the declared program. Ordinary confined
processes cannot request new profiles; only a process whose declaration grants
sandbox delegation may do so. Requests from another user namespace are refused.

A process without network or local IPC authority may still create unnamed
stream and seqpacket socket pairs, which language runtimes use to wake their
own event loops and Rust's Unix process spawner uses to relay child spawn
errors before exec. It cannot bind or connect an abstract socket. AppArmor mediates a pathname
socket through the file rule of its path, so such a process reaches one only
where its declared file authority already lets it write that path. The service's
control socket is granted by path to a process with sandbox delegation and
denied by path to every other process.

### Kernels with coarse Unix socket mediation

If AppArmor is active but its parser reports that the kernel cannot enforce the
fine-grained Unix socket rule, install the updated process-authority binary and
set `OCTOPUS_APPARMOR_UNIX_COMPAT=1`:

- On systemd (`sudo systemctl edit octopus-process-authority.service`):
  ```ini
  [Service]
  Environment=OCTOPUS_APPARMOR_UNIX_COMPAT=1
  ```
  Then run `sudo systemctl restart octopus-process-authority.service`.

- On OpenRC (`/etc/conf.d/octopus-process-authority`):
  ```sh
  OCTOPUS_APPARMOR_UNIX_COMPAT="1"
  ```
  Then run `rc-service octopus-process-authority restart`.

Restart the Octopus runtime for the same Home so its interfaces are launched again.
This option uses AppArmor's family-and-type network rules. Processes without
network or local IPC authority can use Unix stream and seqpacket sockets
(including unnamed socket pairs used by event loops and Rust's process spawner).
The profile still limits other socket families,
filesystem paths and access to the process-authority socket according to its
grant. Profiles delegated to start confined children also receive Unix
seqpacket access for Rust's spawn handshake. Fine-grained mode grants this
access only to unnamed sockets. The parser may still report that it generated
a generic rule for the Unix socket family. This diagnostic is accepted in compatibility mode;
other diagnostics still stop the launch. Enable the override only on a
dedicated host with that kernel limitation. Remove the override and restart
both services to restore fine-grained enforcement after upgrading the kernel.

Library tests that launch confined processes (including `octopus-verifiers`) also
require this service to be installed and running. Without it they fail closed;
installing the distribution AppArmor package alone is not sufficient.

## Process lifetime and recovery

A profile stays installed while its preparation connection is open or its
cgroup contains processes. Descendants remain in that cgroup across forks,
executions and new process groups. This includes a command keeper that outlives
the tool process which created it. The service unloads the profile only after
both conditions have ended. A failed cleanup retains the profile and reports
the error.

Service restart preserves existing profiles, cgroups and their root-owned
records under `/run/octopus-process-authority/leases`. It resumes collection
from those records without restarting commands. Stopping the service prevents
new confined launches; it does not remove confinement from existing processes.
Do not remove its retained state while those processes are alive.

Trusted workspace executors invoke the same installed executable in its
unprivileged `exec` mode. It projects the formed room's readable and writable
roots, operating-system runtime resources, protected read-only subpaths and
network ceiling into another AppArmor profile, then replaces itself with the
command. The command keeps its PID and streams and receives no sandbox-delegation
authority. Protected paths remain protected when absent or atomically replaced;
their ancestor directories cannot be renamed or removed to evade that protection.
No filesystem mount or second sandbox backend is involved.

## Diagnostics and scope

On systemd:

```sh
systemctl status octopus-process-authority.service
journalctl -u octopus-process-authority.service
```

On OpenRC:

```sh
rc-service octopus-process-authority status
cat /var/log/octopus-process-authority.log
```

The service reports profile compilation, peer identity, attachment and cleanup
errors. It does not substitute an unconfined launch when isolation is
unavailable. Distribution AppArmor policy and user-namespace restrictions remain
in force; they are not disabled by the installer.

This component supplies process isolation. It does not convert a macOS Home,
install Linux versions of its providers or make macOS-only integrations
available. Compose a fresh Home with packages and host paths for the target
machine; existing Homes and their execution evidence are not migrated.

The platform contracts are documented by
[AppArmor](https://apparmor.net/man/4.0/apparmor.d/), its
[policy loader](https://manpages.ubuntu.com/manpages/noble/man8/apparmor_parser.8.html)
and the Linux kernel's
[cgroup v2 interface](https://docs.kernel.org/admin-guide/cgroup-v2.html).
