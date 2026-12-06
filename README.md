# Tauri Asset Gstreamer Plugin

This crate provides a GStreamer plugin that enables media playback on Tauri's `asset://` and `tauri://` URIs.

- `asset://` reads files from disk, for `convertFileSrc` URLs.
- `tauri://` reads the audio and video files embedded in the app's frontend, which the Tauri runtime shares with the plugin.

WebKitGTK only hands these URIs to GStreamer when their scheme is listed in `WEBKIT_GST_ALLOWED_URI_PROTOCOLS`; the Tauri runtime sets it.

## Compilation

For basic use:

```sh
cargo build --release
```

For size optimized builds as used in Tauri's bundler, see [/.changes/config.json].

## Usage

To be able to use the compiled artifact you need to set the `GST_PLUGIN_PATH` environment variable to point to the directory containing the compiled plugin at runtime and then you can run your application. For example:

```sh
export GST_PLUGIN_PATH="/path/to/target/release:$GST_PLUGIN_PATH"
./your-tauri-app
```

Alternatively, you can put the plugin in one of the standard GStreamer plugin directories (e.g. `/usr/lib64/gstreamer-1.0` on Linux).

### Flatpak

Works as long as WebKit's sandbox is disabled, which is the case for Tauri apps, because WebKit's web process then shares the app's sandbox, process namespace and environment. The Tauri runtime only sets `GST_PLUGIN_PATH` for deb, rpm and pacman packages, so the Flatpak manifest must install `libgsttauriasset.so` in a directory GStreamer scans, or set `GST_PLUGIN_PATH`.

## Testing

```sh
cargo test
```

Or with verbose output:

```sh
GST_DEBUG=4 cargo test
```

or only information from the plugin:

```sh
GST_DEBUG=tauri_asset:7 cargo test
```
