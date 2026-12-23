import type { ReactNode } from "react";
import type { LucideIcon } from "lucide-react";
import logo from "../assets/logo.png";
import bytekDark from "../assets/bytek-dark.png";
import bytekLight from "../assets/bytek-light.png";

/** Uygulama simgesi (assets/icon-small.svg'den) */
export function Logo({ size = 28 }: { size?: number }) {
  return <img src={logo} width={size} height={size} alt="" draggable={false} />;
}

/** Yapımcının yeri */
export const PLACE = "Tekirdağ/Türkiye";

/** Yapımcının logosu; temaya göre koyu ya da açık hali görünür (index.css) */
export function MakerLogo({ height = 26 }: { height?: number }) {
  return (
    <>
      <img src={bytekDark} height={height} style={{ height }} alt="ByTEK 3D" draggable={false} className="maker-dark" />
      <img src={bytekLight} height={height} style={{ height }} alt="ByTEK 3D" draggable={false} className="maker-light" />
    </>
  );
}

export function IconButton({
  icon: Icon,
  label,
  onClick,
  active,
  disabled,
  size = 17,
  className = "",
}: {
  icon: LucideIcon;
  label: string;
  onClick?: () => void;
  active?: boolean;
  disabled?: boolean;
  size?: number;
  className?: string;
}) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      disabled={disabled}
      onClick={onClick}
      className={`grid h-8 w-8 place-items-center rounded-lg transition-colors disabled:opacity-35 disabled:pointer-events-none ${
        active ? "bg-accent/20 text-accent" : "text-muted hover:bg-panel2 hover:text-fg"
      } ${className}`}
    >
      <Icon size={size} strokeWidth={1.8} />
    </button>
  );
}

export function Button({
  children,
  onClick,
  primary,
  disabled,
  icon: Icon,
  className = "",
}: {
  children: ReactNode;
  onClick?: () => void;
  primary?: boolean;
  disabled?: boolean;
  icon?: LucideIcon;
  className?: string;
}) {
  return (
    <button
      type="button"
      disabled={disabled}
      onClick={onClick}
      className={`inline-flex h-8 items-center gap-2 rounded-lg px-3 font-medium transition disabled:opacity-40 disabled:pointer-events-none ${
        primary ? "brand-gradient text-white  hover:brightness-110" : "border border-line bg-panel2 text-fg hover:border-accent/50"
      } ${className}`}
    >
      {Icon && <Icon size={16} strokeWidth={1.9} />}
      {children}
    </button>
  );
}

export function Divider() {
  return <div className="mx-1 h-5 w-px bg-line" />;
}

export function Spinner({ size = 18 }: { size?: number }) {
  return <div className="spin rounded-full border-2 border-accent/30 border-t-accent" style={{ width: size, height: size }} />;
}
