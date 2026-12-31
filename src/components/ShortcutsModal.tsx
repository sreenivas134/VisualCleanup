import { useEffect, useRef } from "react";
import { X, Keyboard } from "lucide-react";
import { useAppStore } from "../store/useAppStore";

const SHORTCUTS = [
  { key: "Space", desc: "Open Comparison Studio for focused group" },
  { key: "W", desc: "Toggle Split Curtain Wipe (inside photo comparator)" },
  { key: "G", desc: "Toggle Survey Grid for 3+ copies (inside comparator)" },
  { key: "← / →", desc: "Cycle through duplicate copies against pinned Original" },
  { key: "D", desc: "Toggle Delete / Keep on active candidate copy" },
  { key: "+ / -", desc: "Zoom synchronized loupe (1× to 8×)" },
  { key: "1 – 9", desc: "Toggle copy #1–#9 in the focused group" },
  { key: "I", desc: "Toggle right Metadata Inspector panel" },
  { key: "⌘/Ctrl + Z", desc: "Undo last selection change" },
  { key: "?", desc: "Open this keyboard shortcut cheat sheet" },
];

export function ShortcutsModal() {
  const { shortcutsOpen, setShortcutsOpen } = useAppStore();
  const dialogRef = useRef<HTMLDialogElement>(null);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (shortcutsOpen && !dialog.open) dialog.showModal();
    else if (!shortcutsOpen && dialog.open) dialog.close();
  }, [shortcutsOpen]);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    const onClose = () => {
      dialog.returnValue = "";
      setShortcutsOpen(false);
    };
    dialog.addEventListener("close", onClose);
    return () => dialog.removeEventListener("close", onClose);
  }, [setShortcutsOpen]);

  return (
    <dialog
      ref={dialogRef}
      aria-labelledby="shortcuts-dialog-title"
      {...({ closedby: "any" } as Record<string, string>)}
      className="w-full max-w-md m-auto rounded-2xl overflow-hidden shadow-2xl"
    >
      <div
        className="border rounded-2xl overflow-hidden"
        style={{ background: "var(--bg-surface)", borderColor: "var(--border-strong)" }}
      >
        <div
          className="px-5 py-3.5 border-b flex items-center justify-between"
          style={{ borderColor: "var(--border-subtle)" }}
        >
          <h1 id="shortcuts-dialog-title" className="text-sm font-semibold flex items-center gap-2">
            <Keyboard className="w-4 h-4" style={{ color: "var(--brand-orbit)" }} />
            Keyboard Shortcuts
          </h1>
          <button
            type="button"
            onClick={() => dialogRef.current?.close()}
            aria-label="Close shortcuts"
            className="p-1.5 rounded-lg border cursor-pointer hover:opacity-80"
            style={{ borderColor: "var(--border-subtle)" }}
          >
            <X className="w-4 h-4" />
          </button>
        </div>
        <div className="p-4 divide-y text-xs" style={{ borderColor: "var(--border-subtle)" }}>
          {SHORTCUTS.map((s) => (
            <div
              key={s.key}
              className="py-2 flex items-center justify-between gap-4"
              style={{ borderColor: "var(--border-subtle)" }}
            >
              <span style={{ color: "var(--text-secondary)" }}>{s.desc}</span>
              <kbd
                className="px-2 py-0.5 rounded-md border font-mono text-[11px] font-semibold shrink-0"
                style={{ background: "var(--bg-subtle)", borderColor: "var(--border-strong)" }}
              >
                {s.key}
              </kbd>
            </div>
          ))}
        </div>
      </div>
    </dialog>
  );
}
