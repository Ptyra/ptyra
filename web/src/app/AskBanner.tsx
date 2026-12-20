import type { Ask } from "../source.ts";

export function AskBanner({
  ask,
  onAnswer,
}: {
  ask: Ask;
  onAnswer: (askId: string, choice: string) => void;
}) {
  return (
    <div className="banner" data-testid="ask-banner" onMouseDown={event => event.stopPropagation()}>
      <span>
        {ask.occupant ? `${ask.occupant} asks: ` : ""}
        {ask.prompt}
      </span>
      <span className="choices">
        {ask.choices.map((choice, index) => (
          <button
            key={choice}
            type="button"
            className={index === 0 ? "btn" : "btn g"}
            onClick={() => onAnswer(ask.id, choice)}
          >
            {choice}
          </button>
        ))}
      </span>
    </div>
  );
}
