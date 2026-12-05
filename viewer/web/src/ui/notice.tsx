import { useState } from "react";

export function Notice({
  file,
  description,
  limit,
  diagnosticText,
  labels,
  expanded,
}: {
  file?: string;
  description: string;
  limit?: string;
  diagnosticText?: string;
  expanded?: boolean;
  labels: {
    technicalDiagnostic: string;
    copyDiagnostic: string;
    diagnosticCopied: string;
    diagnosticCopyFailed: string;
  };
}) {
  const [copy, setCopy] = useState<{ diagnostic: string; success: boolean }>();
  async function copyDiagnostic(value: string) {
    try {
      await navigator.clipboard.writeText(value);
      setCopy({ diagnostic: value, success: true });
    } catch {
      setCopy({ diagnostic: value, success: false });
    }
  }

  const diagnostic = diagnosticText && (
    <>
      <pre>
        <code>{diagnosticText}</code>
      </pre>
      {navigator.clipboard && (
        <button
          className="text-button"
          onClick={() => void copyDiagnostic(diagnosticText)}
        >
          {labels.copyDiagnostic}
        </button>
      )}
      {copy?.diagnostic === diagnosticText && (
        <span role="status">
          {copy.success ? labels.diagnosticCopied : labels.diagnosticCopyFailed}
        </span>
      )}
    </>
  );
  return (
    <div className="problem" role="alert">
      {file && <strong>{file}</strong>}
      <span>{description}</span>
      {limit && <span>{limit}</span>}
      {diagnostic &&
        (expanded ? (
          <div className="technical-diagnostic">{diagnostic}</div>
        ) : (
          <details className="technical-diagnostic">
            <summary>{labels.technicalDiagnostic}</summary>
            {diagnostic}
          </details>
        ))}
    </div>
  );
}
