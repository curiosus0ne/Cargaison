import { useEffect, useId, useRef, useState } from "react";
import { HelpCircle } from "lucide-react";

interface InfoTooltipProps {
  title?: string;
  content: string;
  align?: "left" | "center" | "right";
  side?: "top" | "bottom";
}

export function InfoTooltip({
  title,
  content,
  align = "center",
  side = "bottom",
}: InfoTooltipProps) {
  const [open, setOpen] = useState(false);
  const [pinned, setPinned] = useState(false);
  const rootRef = useRef<HTMLSpanElement>(null);
  const tooltipId = useId();

  useEffect(() => {
    if (!open && !pinned) return;

    const handleKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setOpen(false);
        setPinned(false);
      }
    };
    const handleOutside = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
        setPinned(false);
      }
    };

    window.addEventListener("keydown", handleKey);
    document.addEventListener("mousedown", handleOutside);
    return () => {
      window.removeEventListener("keydown", handleKey);
      document.removeEventListener("mousedown", handleOutside);
    };
  }, [open, pinned]);

  const alignClass =
    align === "left"
      ? "left-0"
      : align === "right"
        ? "right-0"
        : "left-1/2 -translate-x-1/2";

  const sideClass = side === "top" ? "bottom-full mb-2" : "top-full mt-2";

  const visible = open || pinned;

  return (
    <span
      ref={rootRef}
      className="relative inline-flex items-center align-middle"
      onMouseEnter={() => setOpen(true)}
      onMouseLeave={() => {
        if (!pinned) setOpen(false);
      }}
    >
      <button
        type="button"
        aria-label={title ? `Aide : ${title}` : "Afficher l'aide"}
        aria-expanded={visible}
        aria-describedby={visible ? tooltipId : undefined}
        onClick={() => {
          setPinned((prev) => {
            const next = !prev;
            setOpen(next);
            return next;
          });
        }}
        onFocus={() => setOpen(true)}
        onBlur={() => {
          if (!pinned) setOpen(false);
        }}
        className="inline-flex items-center justify-center rounded-full p-0.5 text-[#8a8f98] hover:text-[#f7f8f8] cursor-pointer"
      >
        <HelpCircle className="w-3.5 h-3.5" />
      </button>

      {visible && (
        <div
          id={tooltipId}
          role="tooltip"
          className={`absolute ${sideClass} ${alignClass} z-50 w-72 rounded-lg bg-[#141516] border border-[#34343a] px-3 py-2.5 text-left text-[12px] leading-relaxed text-[#d0d6e0] shadow-xl pointer-events-auto`}
        >
          {title && (
            <div className="font-medium text-[#f7f8f8] mb-1">{title}</div>
          )}
          <div className="font-normal text-[#d0d6e0]">{content}</div>
        </div>
      )}
    </span>
  );
}
