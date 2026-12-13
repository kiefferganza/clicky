# Wayland support through uinput

Wayland does not let ordinary apps send synthetic input or register global hotkeys, and most current Linux distributions default to it. We support Wayland by writing input through a virtual `uinput` device, which requires the user to be in the `input` group (or run with elevated rights) as a documented setup step. Supporting X11 alone would leave Linux support broken for most users in practice.

## Consequences

- The Toggle Hotkey on Wayland reads keyboards directly from `/dev/input` via `evdev`, using the same `input` group membership. That access lets the app see every key the user presses; the docs must say so.
- Wayland never exposes the pointer's global position, so on Wayland there is no Fixed Point Target Mode, no Self-Click Guard and no Corner Failsafe. The UI shows these as unavailable rather than guessing.

## Considered Options

- X11 only, relying on XWayland: synthetic global input usually fails under Wayland.
- XDG desktop portals (RemoteDesktop / GlobalShortcuts): support varies by compositor and asks the user for permission each session.
