# Plan: UIA-Backend aus Verbatim übernehmen

Verbatim (https://github.com/Neurrone/verbatim, GPL-3.0) baut gerade einen
Rust-Kern für Windows mit UI Automation. Weil Janus ebenfalls unter GPL-3.0
steht, darf Code von dort übernommen werden.

## Schritte

1. **COM und UIA**: Mit dem Crate `windows` (`Win32_UI_Accessibility`)
   `CoInitializeEx` aufrufen und `CUIAutomation8` erzeugen.
2. **Handler registrieren**:
   - `AddFocusChangedEventHandler` → `Event::FocusChanged`
   - `AddPropertyChangedEventHandler` (Name, Value, ToggleState,
     ExpandCollapseState) → `NameChanged` / `ValueChanged` / `StateChanged`
   - `AddStructureChangedEventHandler` → `NodeAdded` / `NodeRemoved`
   - `AddNotificationEventHandler` → `Event::Announcement`
3. **IDs**: NodeId aus der UIA-RuntimeId bilden, z. B. `"uia:42.1.7"`.
4. **Rollen**: `map_control_type()` in `src/lib.rs` ist fertig.
5. **Outposts**: Verbatim fragt jede Anwendung in einem eigenen Thread ab,
   damit ein hängendes Programm nicht alles blockiert. Das übernehmen.
6. **Aktionen**: `InvokePattern.Invoke`, `TogglePattern.Toggle`,
   `SetFocus`.

Interessante Stellen in Verbatim: Ordner `crates/` (Kern und UIA) und
`uia-facts/` (gesammelte Eigenheiten von UIA).

## Unter Wine

Dasselbe Backend kann als Windows-Programm **innerhalb von Wine** laufen.
Statt selbst zu sprechen, schickt es seine `Input`-Nachrichten über einen
Unix-Socket an den Linux-Janus. So erscheinen Wine-Programme im gleichen
Baum wie Linux-Programme. Dafür:

1. Die `Input`-Typen serialisierbar machen (z. B. ein einfaches
   Zeilenformat oder später `serde`).
2. Im Linux-Janus ein `WineBridgeBackend` schreiben, das den Socket liest.
3. Testen, wie weit Wines eigene UIA-Umsetzung schon reicht.
