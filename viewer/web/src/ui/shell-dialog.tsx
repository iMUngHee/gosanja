import { Dialog, Modal, ModalOverlay } from "react-aria-components";
import type { ReactNode } from "react";

export function ShellDialog({
  title,
  variant,
  isOpen,
  onClose,
  children,
}: {
  title: string;
  variant: "settings" | "command" | "url";
  isOpen: boolean;
  onClose: () => void;
  children: ReactNode;
}) {
  return (
    <ModalOverlay
      className="shell-overlay"
      isDismissable
      isOpen={isOpen}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <Modal className={`shell-modal shell-modal-${variant}`}>
        <Dialog aria-label={title}>{children}</Dialog>
      </Modal>
    </ModalOverlay>
  );
}
