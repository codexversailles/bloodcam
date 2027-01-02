---
type: object
cluster: engine
universe: live
status: verified
entity: pkg/bc_ffi/c/bc_os.c
verified_at: bbe19f2
---

# OS Services & TLS (`bc_os.c`)

Windows platform layer: DPAPI secret encryption, Schannel SSPI TLS client (reusable `tx_buf`, `512 KB` send buffer), single-instance mutex, process CPU telemetry (`GetProcessTimes`), atomic file writer, streaming MP4 file handle, `.mp4` listing, window icon (`WM_SETICON`), and window rect persistence.

## Why this shape

Zero external dependencies — uses only built-in Win32 (`crypt32`, `secur32`, `ws2_32`, `shell32`, `user32`, `kernel32`).

## Shape

- Paths & FS: `bc_os_exe_dir`, `bc_os_appdata_dir`, `bc_os_file_exists`, `bc_os_write_atomic`, `bc_os_list_mp4`, `bc_file_open/write/close`, `bc_os_alt_down`, `bc_os_pick_image_file` (`comdlg32`).
- Security & Net: `bc_dpapi_protect/unprotect`, `bc_tls_connect_raw/write_all/read_exact/poll_drain/close`.
- Shell: `bc_shell_single_instance/release_instance/open_folder/apply_window_icon/get_window_rect/set_window_rect`, `bc_query_telemetry` (process CPU %, PDH 3D GPU %, RAM MB, free disk MB; links `pdh`, `psapi`).

Citations: `pkg/bc_ffi/c/bc_os.c:141`, `pkg/bc_ffi/c/bc_os.c:274`, `pkg/bc_ffi/c/bc_os.c:318`, `pkg/bc_ffi/c/bc_os.c:639`

## Connected to

- **owns:** TLS slots (`g_tls_slots[16]`), instance mutex, CPU telemetry baseline
- **owned-by:** `pkg/bc_ffi`
- **joins:** `RtmpPub` (Schannel TLS), `src/ui/app.blood` (persistence, streaming MP4, window icon/rect)
- **looks-like-but-is-not:** `std.sys.Fs` (Blood stdlib filesystem)

## If you change this

- **Hits:** `pkg/bc_ffi/native.blood`, `pkg/bc_ffi/c/bc_rtmp.c`, `src/ui/app.blood`, `src/main.blood`.
- **Does not hit:** `pkg/bc_core/*`, `pkg/bc_proto/*`.

## Surfaces

| Surface | Role |
|---|---|
| `src/ui/app.blood` | settings/profiles persistence, streaming MP4, icon/rect, CPU % |
| `bc_rtmp.c` | TLS transport for `rtmps://` |

## See

- Source: `pkg/bc_ffi/c/bc_os.c`
