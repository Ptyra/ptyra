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
}: {
  label: string;
  testId: string;
  onCancel: () => void;
  onSubmit: () => void;
  children: ReactNode;
}) {
  const [back] = useState(() => document.activeElement as HTMLElement | null);
  useEffect(() => () => back?.focus(), [back]);
  return (
    <div className="dialog-back" data-testid={testId}>
      <form
        className="dialog"
        role="dialog"
        aria-label={label}
        onSubmit={(event) => {
          event.preventDefault();
          onSubmit();
        }}
        onKeyDown={(event) => {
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
