import { useEffect, useMemo, useRef, useState } from "react";
import type { Translator } from "../i18n";
import type { Folder, SavedSearch } from "../lib/types";
import { Icon } from "./icons";

export interface CommandItem {
  id: string;
  label: string;
  hint?: string;
  run: () => void;
}

interface CommandPaletteProps {
  open: boolean;
  t: Translator;
  folders: Folder[];
  savedSearches: SavedSearch[];
  onClose: () => void;
  onCompose: () => void;
  onRefresh: () => void;
  onSettings: () => void;
  onSelectFolder: (folderId: number) => void;
  onRunSearch: (query: string, name: string) => void;
}

export function CommandPalette({
  open,
  t,
  folders,
  savedSearches,
  onClose,
  onCompose,
  onRefresh,
  onSettings,
  onSelectFolder,
  onRunSearch,
}: CommandPaletteProps) {
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  const commands = useMemo<CommandItem[]>(() => {
    const items: CommandItem[] = [
      { id: "compose", label: t("compose.titleNew"), hint: "c", run: onCompose },
      { id: "refresh", label: t("nav.refresh"), run: onRefresh },
      { id: "settings", label: t("settings.title"), run: onSettings },
    ];
    for (const folder of folders) {
      items.push({
        id: `folder-${folder.id}`,
        label: folder.name,
        hint: t("list.thread"),
        run: () => onSelectFolder(folder.id),
      });
    }
    for (const search of savedSearches) {
      items.push({
        id: `search-${search.id}`,
        label: search.name,
        hint: search.query,
        run: () => onRunSearch(search.query, search.name),
      });
    }
    return items;
  }, [folders, onCompose, onRefresh, onSettings, onRunSearch, savedSearches, t]);

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase();
    if (!needle) return commands;
    return commands.filter(
      (item) =>
        item.label.toLowerCase().includes(needle) ||
        (item.hint ?? "").toLowerCase().includes(needle),
    );
  }, [commands, query]);

  useEffect(() => {
    if (!open) return undefined;
    setQuery("");
    setActive(0);
    const focus = window.setTimeout(() => inputRef.current?.focus(), 10);
    return () => window.clearTimeout(focus);
  }, [open]);

  useEffect(() => {
    setActive(0);
  }, [query]);

  if (!open) return null;

  const run = (item: CommandItem | undefined) => {
    if (!item) return;
    onClose();
    item.run();
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center bg-ink-900/25 pt-[14vh] p-6"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label={t("command.title")}
        className="w-[520px] max-w-full overflow-hidden rounded-md border border-line-strong bg-paper-0 shadow-[0_24px_60px_-24px_rgba(30,28,25,0.45)]"
        onKeyDown={(event) => {
          if (event.key === "Escape") {
            event.preventDefault();
            onClose();
          } else if (event.key === "ArrowDown") {
            event.preventDefault();
            setActive((value) => Math.min(filtered.length - 1, value + 1));
          } else if (event.key === "ArrowUp") {
            event.preventDefault();
            setActive((value) => Math.max(0, value - 1));
          } else if (event.key === "Enter") {
            event.preventDefault();
            run(filtered[active]);
          }
        }}
      >
        <div className="flex items-center gap-2 border-b border-line px-4 py-3">
          <Icon name="search" size={15} className="text-ink-400" />
          <input
            ref={inputRef}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder={t("command.placeholder")}
            aria-label={t("command.placeholder")}
            className="min-w-0 flex-1 bg-transparent text-[13px] text-ink-900 outline-none placeholder:text-ink-300"
          />
          <span className="text-[10px] text-ink-300">Esc</span>
        </div>
        <ul className="max-h-[50vh] overflow-y-auto py-1" data-testid="command-list">
          {filtered.length === 0 ? (
            <li className="px-4 py-6 text-center text-[12px] text-ink-400">
              {t("command.empty")}
            </li>
          ) : (
            filtered.map((item, index) => (
              <li key={item.id}>
                <button
                  type="button"
                  aria-current={index === active ? "true" : undefined}
                  onMouseEnter={() => setActive(index)}
                  onClick={() => run(item)}
                  className={[
                    "flex w-full items-center justify-between gap-3 px-4 py-2 text-left text-[12.5px] transition-colors",
                    index === active
                      ? "bg-brass-100/70 text-ink-900"
                      : "text-ink-700 hover:bg-paper-1",
                  ].join(" ")}
                >
                  <span className="truncate">{item.label}</span>
                  {item.hint && (
                    <span className="max-w-[180px] shrink-0 truncate text-[10.5px] text-ink-400">
                      {item.hint}
                    </span>
                  )}
                </button>
              </li>
            ))
          )}
        </ul>
      </div>
    </div>
  );
}
