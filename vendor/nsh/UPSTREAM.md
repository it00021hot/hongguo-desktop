# Controlled Native Shell source

Source: https://github.com/longbridge/nsh

Release: v0.7.2

Commit: 0c29b5e3351128f489fe53bfb167160801707191

The source snapshot keeps all upstream crates, workspace metadata and licenses,
compile-time fixtures, and workspace member examples. The website and unrelated
example applications are omitted. All application NSH dependencies must resolve
to this one tree. The Cargo and Git caches are never patched in place.

Windows native components can request compositor-paced drawing through
`ComponentContext::request_frames` and report continued demand with
`NativeComponent::needs_frames`. The component host uses the same surface
`on_draw_frame` client as native Video, with a weak host reference and one
pump per component. The mounted root supplies both the owning HWND and the
invalidation callback; detached components do not fall back to the host.
The optional `NativeComponent::prepare_frame` hook advances native content
outside paint. Its return value requests a repaint of its actual window,
not all windows. No independent display clock is introduced. Remove this
bridge when upstream provides equivalent scheduling and window routing.

Local changes include the Windows backend's same-canvas high-precision display
composition. Native MediaEngine video maps its SDR BGRA8 frames from sRGB to
linear scRGB on the GPU before drawing on an FP16 canvas, including the current
display's SDR white scaling. The standard SDR canvas retains direct bitmap drawing.
Refreshing this snapshot must keep the `Win32_Devices_Display` workspace feature,
`SwapChain::presentation`, `ComponentContext::{output_color_info, drawing_device_generation}`,
`AppOptions::output_color_mode` with `output::configure` in `AppView::make`,
and the `output::{format, check_device, configure_swap_chain}` hooks in `gfx.rs`;
upstream 0.7.0 dropped those surfaces. Remove this bridge when
upstream provides equivalent native-video color management.

Windows native Video emits the actual Media Engine position for the initial
paused frame and asynchronous paused seek completion. Without this one-shot
progress event, an embedding player cannot distinguish a completed paused
seek from one that is still buffering. Remove when upstream reports it.

Windows image views also convert premultiplied SDR BGRA8 to linear FP16
on scRGB output via `output::sdr_bitmap`. Their bitmap cache tracks the device,
mode and SDR white level, and charges the larger GPU format when first used.
Keep the image conversion when refreshing the Windows renderer.

macOS packaging signs nested `*.dylib` files inside the app bundle before
signing the bundle itself, because `nativeHost` stage injects unsigned media
libraries into `Contents/Frameworks`. Remove this when upstream signs nested
code before `codesign --verify --deep --strict`.
Android additionally exposes a
conservative `SurfaceComposition.supports(View)` admission check: separate HDR
surfaces are excluded under Canvas shaders/transitions, masks, rounded ancestor clipping,
nonidentity transforms, or partial ancestor opacity. Intersecting sibling overlays
and their descendants are also checked for transforms, partial opacity and
shader/mask composition; their own rounded button clips remain permitted. Rectangular video surfaces
stay below the NSH window so sibling controls remain visible. These changes are intended to be
proposed upstream and removed when an upstream release provides the same API.

Windows native path dialogs reuse the alert dialog's focused-app-window
selection instead of attaching to the hidden embedding host. The host remains
the owner when the app has no native window of its own.

Windows screen presence subscribes to `GUID_SESSION_DISPLAY_STATUS`, as required
for interactive user-mode applications, instead of the console monitor's
`GUID_CONSOLE_DISPLAY_STATE`. Remote Desktop and Hyper-V enhanced sessions must
follow their own display state when the console display is off. Lock, disconnect,
minimize and window-cloaking lifecycle handling is retained.

NSH v0.7.2 handles app_window visibility in the upstream lifecycle and
refreshes it on `WM_WINDOWPOSCHANGED`. The local monitor color refresh in
that message is retained. The local `ComponentContext::window_hwnd` also
continues to expose the hosting app window to nonvisual components without
requiring `placed()` reparenting.

On Android API 26–29, the bottom safe-area and native tab-bar insets are capped by the stable system-bar
inset. The legacy system-window inset also includes the IME during `adjustResize`;
using it as a safe area gives the native tab bar a keyboard-sized bottom padding.
The legacy system-window inset above the stable bottom inset also supplies the IME height.
Keyboard overlap is reduced by the space below the embedded view, so resized windows do not
receive duplicate keyboard padding, while fullscreen windows can use the same keyboard
environment and padding APIs as Android 11+. Remove this patch when upstream reports legacy IME overlap.

The pinned CLI supports an embedding application's `nativeHost` configuration:
`build` and `stage` are argument arrays, and `hosts` maps a target to its native
runner path (`{profile}` and `{triple}` are substituted). Builds run in the app
directory; staging runs before desktop archives or Apple signing. Android uses
the supplied dex/library directory and its optional manifest/resources/assets, while
NSH still assembles, aligns and signs APK/AAB output. `android.activity` selects
the embedding activity. Missing outputs or ABIs are fatal. This project-specific
extension is not part of upstream 0.7.0; users must build this CLI. It preserves
custom JNI components and static-codec relinking without maintaining a second
packager or production signing pipeline. `android.abis` supplies the default ABI
list and `nativeHost.displayNames` holds localized product names; UI catalogs and
platform labels are generated from the same metadata. Native-host packaging skips
the UI description build because its host is supplied independently, so relinking
recipients can repackage a replacement binary without recompiling application code.
It should be proposed upstream and
removed when the released CLI offers equivalent native-host integration.

Android platform lookup also accepts stable SDK directories whose package names
include a minor API suffix, by checking `source.properties`; preview SDKs are not
substituted for the requested stable API.

Windows packaging accepts `windows.installerLanguage`, the alphanumeric stem of an
Inno Setup bundled language file (for example, `ChineseSimplified`). It adds the
native `[Languages]` entry to the generated installer script; absent configuration
keeps Inno Setup's default language. Missing compiler translations fail compilation.

`windows.displayName` sets the installer, shortcut and uninstall-list labels while
retaining the executable, install directory and AppId. Upgrades check each shortcut's
target before replacing it or removing a legacy shortcut. Shortcuts use a content-addressed
icon included in both Windows installers and update archives.

Desktop pointer presses release a control's keyboard focus when they land on
plain content outside it. macOS returns the responder to the current window's
root, and Windows clears the focus recorded for that window. Text selection and
hosted editors retain their pointer handling.

