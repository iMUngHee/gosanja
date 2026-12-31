import { useState, type ReactNode } from "react";
import { Button, Disclosure, DisclosurePanel } from "react-aria-components";
import "./notice.css";

export function StatePanel({
  title,
  reason,
  children,
  heading: Heading = "h2",
}: {
  title: string;
  reason?: string;
  children?: ReactNode;
  heading?: "h1" | "h2" | "h3";
}) {
  return (
    <section className="viewer-state" aria-label={title}>
      <Heading className="viewer-state-title">{title}</Heading>
      {reason && <p className="viewer-state-reason">{reason}</p>}
      {children}
    </section>
  );
}

export function Notice({
  file,
  detailFile,
  description,
  limit,
  diagnosticText,
  labels,
}: {
  file?: string;
  detailFile?: string;
  description: string;
  limit?: string;
  diagnosticText?: string;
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
      {detailFile && <strong>{detailFile}</strong>}
      <pre>
        <code>{diagnosticText}</code>
      </pre>
      {navigator.clipboard && (
        <button
          type="button"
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
      {diagnostic && (
        <Disclosure className="technical-diagnostic">
          <Button
            slot="trigger"
            className="diagnostic-trigger disclosure-chevron text-button"
          >
            {labels.technicalDiagnostic}
          </Button>
          <DisclosurePanel>{diagnostic}</DisclosurePanel>
        </Disclosure>
      )}
    </div>
  );
}

export function BuildNotice({
  changes,
  title,
  reason,
}: {
  changes: string[];
  title: string;
  reason: string;
}) {
  if (!changes.length) return null;
  return (
    <p className="build-notice">
      <strong>{title}</strong> <bdi>{changes.join(" · ")}</bdi> {reason}
    </p>
  );
}
