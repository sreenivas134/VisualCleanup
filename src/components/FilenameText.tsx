import { splitFileName } from "../lib/format";

interface FilenameTextProps {
  name: string;
  className?: string;
}

/**
 * Extension-preserving single-line truncation:
 * Keeps full text in DOM for accessibility, copy, and find-in-page while
 * keeping the file extension visible when narrow.
 */
export function FilenameText({ name, className = "" }: FilenameTextProps) {
  const { stem, ext } = splitFileName(name);
  return (
    <span className={`filename-truncate ${className}`} title={name}>
      <span className="filename-stem">{stem}</span>
      {ext && <span className="filename-ext">{ext}</span>}
    </span>
  );
}
