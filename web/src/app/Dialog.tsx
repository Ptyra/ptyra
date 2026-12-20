import { useEffect, useState, type ReactNode } from "react";

/**
 * A modal that holds the keyboard while open, so Enter and Escape never reach a pane:
 * Enter activates the focused button or submits, and Escape cancels. When it closes it
 * gives focus back to the element that had it, normally the pane's terminal input.
 */
export function Dialog({
  label,
  testId,
  onCancel,
  onSubmit,
  children,
  style,
}: {
  label: string;
  testId: string;
  onCancel: () => void;
  onSubmit: () => void;
  children: ReactNode;
  style?: React.CSSProperties;
}) {
  const [back] = useState(() => document.activeElement as HTMLElement | null);
  useEffect(() => () => back?.focus(), [back]);
  return (
    <div className="dialog-back" data-testid={testId}>
      <form
        className="dialog"
        style={style}
        role="dialog"
        aria-modal="true"
        aria-label={label}
        onSubmit={(event) => {
          event.preventDefault();
          onSubmit();
        }}
        onKeyDown={(event) => {
          if (event.key === "Tab") {
            const controls = event.currentTarget.querySelectorAll<HTMLElement>(
              'button:enabled, input:enabled, select:enabled, textarea:enabled, [tabindex="0"]',
            );
            const first = controls[0];
            const last = controls[controls.length - 1];
            if (event.target === (event.shiftKey ? first : last)) {
              event.preventDefault();
              (event.shiftKey ? last : first)?.focus();
            }
          }
          if (event.key === "Escape") {
            event.preventDefault();
            onCancel();
          }
        }}
      >
        {children}
      </form>
    </div>
  );
}
