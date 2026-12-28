# Troubleshooting

Get the file for your system from the [latest release](https://github.com/RamenNuudlss/NuudlTunes/releases/latest).

## Windows

**SmartScreen stops the first start.** The build is not code-signed. Choose **More info**, then **Run anyway**.

**The update popup says the app may not change files in its folder.** Move `NuudlTunes-windows-x64.exe` out of a protected place such as `Program Files`, for example to your Documents, or replace it by hand with the file from the latest release.

## Running in the background

**The icon is not by the clock.** Windows keeps new icons under the **^** arrow; drag it down to the taskbar to have it in sight. Starting NuudlTunes again opens its window too.

**On Linux the setting turns itself off.** The desktop has no tray. GNOME needs the AppIndicator extension. Under Wayland, which lets no app hide its window, the window is minimized instead.

## Settings from Flacora did not come over

They are copied only when NuudlTunes starts for the first time. To copy them again, close both apps, rename or delete the `NuudlTunes` folder in `%LOCALAPPDATA%` (on Linux `~/.local/share/nuudltunes`) and start NuudlTunes. This resets what you changed in NuudlTunes since.

## macOS

There is no ready-made Mac build; see [Building](BUILDING.md). A build of your own is ad-hoc signed. If macOS blocks it, clear the quarantine attribute and open it again:

```sh
xattr -dr com.apple.quarantine /Applications/NuudlTunes.app
```

## Linux

In the download folder:

```sh
chmod +x NuudlTunes-linux-x64.AppImage
./NuudlTunes-linux-x64.AppImage
```

If it does not start, install FUSE (`sudo apt install fuse3`) or run it with
`--appimage-extract-and-run`.

### CloakBrowser sandbox on Ubuntu 23.10+

Ubuntu 23.10+ restricts the unprivileged user namespaces Chromium uses for its
sandbox. Browser-based extensions automatically retry with `--no-sandbox`
when that restriction is encountered. If you prefer to keep Chromium's user-namespace
sandbox enabled, an administrator can grant permission with an AppArmor profile:

1. Find `chromium-<version>/chrome` inside `~/.local/share/nuudltunes/cloakbrowser`.
   If you set `XDG_DATA_HOME`, use `$XDG_DATA_HOME/nuudltunes/cloakbrowser`.
   If you set `NUUDLTUNES_HOME`, use `$NUUDLTUNES_HOME/cloakbrowser` instead.
   For a custom CloakBrowser executable selected in **Settings → Helpers**, use its path.
2. Use `sudoedit /etc/apparmor.d/nuudltunes-cloakbrowser` and replace the example path
   below with the full path to that executable.

   ```text
   abi <abi/4.0>,
   include <tunables/global>

   profile nuudltunes-cloakbrowser "/absolute/path/to/cloakbrowser/chromium-<version>/chrome" flags=(unconfined) {
     userns,
   }
   ```

3. Load it with `sudo apparmor_parser -r /etc/apparmor.d/nuudltunes-cloakbrowser`, then
   retry the job. If a browser update changes the executable path, update and
   reload the profile.

See the [Ubuntu release notes](https://documentation.ubuntu.com/release-notes/24.04/#unprivileged-user-namespace-restrictions).
