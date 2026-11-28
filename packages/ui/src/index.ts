/** Plane light theme token names (CSS variables in tokens.css) */
export const THEME_TOKENS = {
  bgCanvas: "--bg-canvas",
  bgSurface: "--bg-surface",
  bgSurface2: "--bg-surface-2",
  bgSidebar: "--bg-sidebar",
  textPrimary: "--text-primary",
  textSecondary: "--text-secondary",
  textTertiary: "--text-tertiary",
  borderSubtle: "--border-subtle",
  accentPrimary: "--accent-primary",
  accentPrimaryHover: "--accent-primary-hover",
  accentSoft: "--accent-soft",
  dangerOverdue: "--danger-overdue",
  sidebarWidth: "--sidebar-width",
  sidebarWidthCollapsed: "--sidebar-width-collapsed",
  headerHeight: "--header-height",
  motionShell: "--motion-shell",
} as const;

export const ACCENT_PRIMARY = "#006399";

/** 壳层布局常量（与 tokens.css 对齐） */
export const SHELL_LAYOUT = {
  sidebarWidthPx: 240,
  sidebarCollapsedPx: 64,
  headerHeightPx: 52,
} as const;
