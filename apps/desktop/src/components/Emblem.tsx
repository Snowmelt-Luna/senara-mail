interface EmblemProps {
  size?: number;
  className?: string;
}

/** 细线信封 + 衬线 S —— 品牌徽记（矢量，适配任意缩放） */
export function Emblem({ size = 96, className }: EmblemProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 120 120"
      fill="none"
      className={className}
      aria-hidden="true"
    >
      <rect
        x="18"
        y="34"
        width="84"
        height="58"
        rx="4"
        stroke="currentColor"
        strokeWidth="1.6"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <path
        d="M20 38.5 60 66l40-27.5"
        stroke="currentColor"
        strokeWidth="1.6"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <text
        x="60"
        y="82"
        textAnchor="middle"
        fontFamily='"Instrument Serif", Georgia, "Times New Roman", serif'
        fontSize="26"
        fill="var(--color-brass-600)"
      >
        S
      </text>
    </svg>
  );
}
