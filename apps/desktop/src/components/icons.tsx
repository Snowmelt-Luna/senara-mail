export type IconName =
  | "inbox"
  | "sent"
  | "drafts"
  | "archive"
  | "spam"
  | "trash"
  | "all"
  | "folder"
  | "star"
  | "paperclip"
  | "search"
  | "plus"
  | "refresh"
  | "settings"
  | "mail"
  | "close";

const PATHS: Record<IconName, string> = {
  inbox: "M4 13h16M4 5h16v14H4zM4 13l2 4h12l2-4",
  sent: "M4 12l16-7-6 16-3-7-7-2z",
  drafts: "M6 4h9l4 4v12H6zM15 4v4h4",
  archive: "M4 7h16v3H4zM5 10v9h14v-9M9 13h6",
  spam: "M12 4l8 14H4zM12 10v4M12 16.5v.2",
  trash: "M5 7h14M10 7V5h4v2M7 7l1 12h8l1-12",
  all: "M4 6h16M4 12h16M4 18h10",
  folder: "M4 6h6l2 2h8v10H4z",
  star: "M12 4l2.4 5 5.6.7-4.1 3.9 1 5.4L12 16.4 7.1 19l1-5.4L4 9.7 9.6 9z",
  paperclip: "M9 12l5.5-5.5a3 3 0 1 1 4.2 4.2L11 18.4a5 5 0 0 1-7-7L12 3.4",
  search: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-3.5-3.5",
  plus: "M12 5v14M5 12h14",
  refresh: "M20 11a8 8 0 0 0-14.9-3.5M4 13a8 8 0 0 0 14.9 3.5M5 4v4h4M19 20v-4h-4",
  settings:
    "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM12 3.5v2.2M12 18.3v2.2M3.5 12h2.2M18.3 12h2.2M6 6l1.6 1.6M16.4 16.4 18 18M18 6l-1.6 1.6M7.6 16.4 6 18",
  mail: "M4 6h16v12H4zM4 7l8 6 8-6",
  close: "M6 6l12 12M18 6L6 18",
};

interface IconProps {
  name: IconName;
  size?: number;
  className?: string;
  /** Fill the path (used for the starred state). */
  filled?: boolean;
}

export function Icon({ name, size = 16, className, filled = false }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill={filled ? "currentColor" : "none"}
      className={className}
      aria-hidden="true"
    >
      <path
        d={PATHS[name]}
        stroke="currentColor"
        strokeWidth="1.4"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}
