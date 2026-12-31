interface BrandLogoProps {
  size?: "sm" | "md" | "lg";
  showWordmark?: boolean;
  showSubBrand?: boolean;
  className?: string;
}

const ICON_SIZES = {
  sm: "w-8 h-8",
  md: "w-10 h-10",
  lg: "w-12 h-12",
};

const WORDMARK_SIZES = {
  sm: "text-base",
  md: "text-lg",
  lg: "text-xl",
};

/**
 * VisualCleanup brand mark designed in the srishti.io visual language:
 * Preserves srishti.io's signature outer dual orbit arcs and midnight/violet palette
 * framing a ghost duplicate layer swept behind a crisp Original media frame.
 */
export function BrandLogo({
  size = "md",
  showWordmark = true,
  showSubBrand = false,
  className = "",
}: BrandLogoProps) {
  return (
    <span className={`inline-flex items-center gap-3 select-none group ${className}`}>
      <svg
        viewBox="0 0 64 64"
        fill="none"
        xmlns="http://www.w3.org/2000/svg"
        aria-hidden="true"
        className={`${ICON_SIZES[size]} shrink-0 transition-transform duration-300 group-hover:scale-105`}
      >
        {/* srishti.io signature outer dual orbit arcs */}
        <path
          d="M 9.5 19 A 26 26 0 0 1 54.5 19"
          stroke="var(--brand-orbit)"
          strokeWidth="3.9"
          strokeLinecap="round"
        />
        <path
          d="M 54.5 45 A 26 26 0 0 1 9.5 45"
          stroke="var(--brand-orbit)"
          strokeWidth="3.9"
          strokeLinecap="round"
        />

        {/* Ghost duplicate frame behind */}
        <rect
          x="15.2"
          y="17.2"
          width="22.4"
          height="19.6"
          rx="4.4"
          fill="var(--brand-ghost-fill)"
          stroke="var(--brand-orbit)"
          strokeOpacity="0.5"
          strokeWidth="1.8"
          strokeDasharray="3 2.1"
        />

        {/* Front pristine Original media frame */}
        <rect
          x="23.2"
          y="24.4"
          width="24.4"
          height="21.2"
          rx="4.8"
          fill="var(--bg-surface)"
          stroke="var(--brand-mark)"
          strokeWidth="2.5"
        />

        {/* srishti-inspired flowing S-wave media silhouette */}
        <path
          d="M 26.8 40.9 C 30.6 34.7 35.4 36.8 39.0 32.2 C 41.0 29.6 42.9 31.6 44.2 34.2 L 44.2 41.5 C 44.2 42.3 43.5 42.9 42.7 42.9 L 28.2 42.9 C 27.1 42.9 26.3 41.8 26.8 40.9 Z"
          fill="var(--brand-mark)"
        />
        <circle cx="31.5" cy="30.8" r="2.15" fill="var(--brand-orbit)" />

        {/* Precision cleanup sparkle */}
        <path
          d="M 45.2 15.2 L 46.3 18.5 L 49.6 19.6 L 46.3 20.7 L 45.2 24.0 L 44.1 20.7 L 40.8 19.6 L 44.1 18.5 Z"
          fill="var(--brand-orbit)"
        />
      </svg>

      {showWordmark && (
        <span className="flex flex-col leading-none text-left">
          <span className={`font-extrabold tracking-tight ${WORDMARK_SIZES[size]}`}>
            Visual<span style={{ color: "var(--brand-orbit)" }}>Cleanup</span>
          </span>
          {showSubBrand && (
            <span
              className="text-[11px] font-medium tracking-tight mt-0.5"
              style={{ color: "var(--text-muted)" }}
            >
              by srishti.io
            </span>
          )}
        </span>
      )}
    </span>
  );
}
