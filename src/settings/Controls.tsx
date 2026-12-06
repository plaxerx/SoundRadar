import { useEffect, useRef, useState, type ReactNode } from "react";

interface SliderProps {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  /** Shown as a percentage when true, otherwise the raw number. */
  percent?: boolean;
  unit?: string;
  hint?: string;
  disabled?: boolean;
  onChange: (v: number) => void;
}

/**
 * Slider with a numeric box. Sliders alone made precise, repeatable tuning
 * impossible — you could never return to a value you liked.
 */
export function Slider({
  label,
  value,
  min,
  max,
  step,
  percent,
  unit,
  hint,
  disabled,
  onChange,
}: SliderProps) {
  const toDisplay = (v: number) => (percent ? Math.round(v * 100) : v);
  const fromDisplay = (v: number) => (percent ? v / 100 : v);
  const [text, setText] = useState(String(toDisplay(value)));
  const editing = useRef(false);

  useEffect(() => {
    if (!editing.current) setText(String(toDisplay(value)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [value, percent]);

  const commit = (raw: string) => {
    const n = Number(raw);
    if (!Number.isFinite(n)) {
      setText(String(toDisplay(value)));
      return;
    }
    const clamped = Math.min(max, Math.max(min, fromDisplay(n)));
    onChange(clamped);
    setText(String(toDisplay(clamped)));
  };

  return (
    <div className={`field ${disabled ? "field-disabled" : ""}`}>
      <div className="field-head">
        <label htmlFor={`s-${label}`}>{label}</label>
        <span className="numbox">
          <input
            type="number"
            value={text}
            min={toDisplay(min)}
            max={toDisplay(max)}
            step={percent ? 1 : step}
            disabled={disabled}
            onFocus={() => (editing.current = true)}
            onChange={(e) => setText(e.target.value)}
            onBlur={(e) => {
              editing.current = false;
              commit(e.target.value);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter") (e.target as HTMLInputElement).blur();
            }}
          />
          <span className="unit">{percent ? "%" : unit ?? ""}</span>
        </span>
      </div>
      <input
        id={`s-${label}`}
        type="range"
        min={min}
        max={max}
        step={step}
        value={value}
        disabled={disabled}
        onChange={(e) => onChange(Number(e.target.value))}
      />
      {hint && <p className="hint">{hint}</p>}
    </div>
  );
}

interface ToggleProps {
  label: string;
  checked: boolean;
  hint?: string;
  disabled?: boolean;
  onChange: (v: boolean) => void;
}

export function Toggle({ label, checked, hint, disabled, onChange }: ToggleProps) {
  return (
    <div className={`toggle-row ${disabled ? "field-disabled" : ""}`}>
      <label className="toggle">
        <input
          type="checkbox"
          checked={checked}
          disabled={disabled}
          onChange={(e) => onChange(e.target.checked)}
        />
        <span>{label}</span>
      </label>
      {hint && <p className="hint">{hint}</p>}
    </div>
  );
}

interface CardProps {
  title: string;
  subtitle?: string;
  actions?: ReactNode;
  children: ReactNode;
}

export function Card({ title, subtitle, actions, children }: CardProps) {
  return (
    <section className="card">
      <header className="card-head">
        <div>
          <h2>{title}</h2>
          {subtitle && <p className="card-sub">{subtitle}</p>}
        </div>
        {actions && <div className="card-actions">{actions}</div>}
      </header>
      <div className="card-body">{children}</div>
    </section>
  );
}

interface SelectProps<T extends string> {
  label: string;
  value: T;
  options: Array<{ value: T; label: string }>;
  hint?: string;
  disabled?: boolean;
  onChange: (v: T) => void;
}

export function Select<T extends string>({ label, value, options, hint, disabled, onChange }: SelectProps<T>) {
  return (
    <div className={`field ${disabled ? "field-disabled" : ""}`}>
      <label className="field-label">
        <span>{label}</span>
        <select value={value} disabled={disabled} onChange={(e) => onChange(e.target.value as T)}>
          {options.map((o) => (
            <option key={o.value} value={o.value}>
              {o.label}
            </option>
          ))}
        </select>
      </label>
      {hint && <p className="hint">{hint}</p>}
    </div>
  );
}
