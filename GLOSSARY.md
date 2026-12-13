# Auto Click

A general-purpose desktop auto clicker for macOS, Windows and Linux. It sends repeated synthetic mouse clicks on the user's behalf until told to stop.

## Language

### Running

**Click Run**:
One continuous session of automatic clicking, from start until a Stop Condition is met or the user toggles it off.
_Avoid_: Session, job, loop

**Toggle Hotkey**:
The global keyboard shortcut that starts a Click Run when idle and stops it when running, regardless of which app has focus.
_Avoid_: Shortcut, trigger key

**Stop Condition**:
The rule that ends a Click Run on its own: Until Stopped (default), After N Clicks, or After Duration.
_Avoid_: Limit, end rule

**Countdown**:
The short wait between pressing the on-screen Start button and the first Click Action, giving the user time to move the pointer away. Starting with the Toggle Hotkey skips it.
_Avoid_: Delay, warm-up

**Self-Click Guard**:
The rule that no Click Action is sent while the pointer is over the app's own window.
_Avoid_: Window protection

**Corner Failsafe**:
Stopping a Click Run by moving the pointer into any screen corner. Applies in Cursor Target Mode only, and not on Wayland.
_Avoid_: Panic, kill switch

### Clicking

**Click Action**:
The single synthetic input sent each tick: a mouse button (left, right, middle) and a click kind (single or double).
_Avoid_: Click type, event

**Interval**:
The base time between two consecutive Click Actions in a Click Run.
_Avoid_: Delay, rate, speed

**Jitter**:
An optional random amount added to or subtracted from the Interval on each tick, bounded by a user-set maximum.
_Avoid_: Randomization, variance, humanization

**Target Mode**:
Where each Click Action lands: Cursor (wherever the pointer currently is) or Fixed Point (a coordinate the user picked).
_Avoid_: Click location, position mode

**Fixed Point**:
A screen coordinate the user picks before a Click Run; every Click Action in that run lands there.
_Avoid_: Saved position, pin
