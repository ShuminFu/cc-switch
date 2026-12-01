import type { Story } from "@ladle/react";
import { action } from "@ladle/react";
import { useState } from "react";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";

export default { title: "Dialogs" };

export const BasicDialog: Story = () => {
  const [open, setOpen] = useState(true);
  return (
    <>
      <Button onClick={() => setOpen(true)}>Open dialog</Button>
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Edit provider</DialogTitle>
            <DialogDescription>
              Dialog primitive with header, body and footer.
            </DialogDescription>
          </DialogHeader>
          <p className="text-sm">Body content.</p>
          <DialogFooter>
            <Button variant="outline" onClick={() => setOpen(false)}>
              Cancel
            </Button>
            <Button onClick={() => setOpen(false)}>Save</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
};

export const ConfirmDestructive: Story<{ withCheckbox: boolean }> = ({
  withCheckbox,
}) => (
  <ConfirmDialog
    isOpen
    title="Delete provider?"
    message="This removes the provider and its usage history."
    confirmText="Delete"
    variant="destructive"
    checkboxLabel={withCheckbox ? "Also delete the live config" : undefined}
    onConfirm={action("confirm")}
    onCancel={action("cancel")}
  />
);
ConfirmDestructive.args = { withCheckbox: false };

export const ConfirmInfo: Story = () => (
  <ConfirmDialog
    isOpen
    title="Restart required"
    message="The proxy restarts to apply the new port."
    variant="info"
    onConfirm={action("confirm")}
    onCancel={action("cancel")}
  />
);
