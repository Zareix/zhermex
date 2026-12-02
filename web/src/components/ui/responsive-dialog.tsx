import * as React from "react";
import { cn } from "cn";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog";
import {
  Drawer,
  DrawerClose,
  DrawerContent,
  DrawerDescription,
  DrawerFooter,
  DrawerHeader,
  DrawerTitle,
  DrawerTrigger,
} from "@/components/ui/drawer";
import { useIsMobile } from "@/hooks/use-mobile";

const ResponsiveDialogContext = React.createContext<{ isMobile: boolean }>({
  isMobile: false,
});

function useResponsiveDialog() {
  return React.useContext(ResponsiveDialogContext);
}

interface ResponsiveDialogProps {
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
  children?: React.ReactNode;
}

function ResponsiveDialog({
  open,
  defaultOpen,
  onOpenChange,
  children,
}: ResponsiveDialogProps) {
  const isMobile = useIsMobile();

  return (
    <ResponsiveDialogContext.Provider value={{ isMobile }}>
      {isMobile ? (
        <Drawer
          open={open}
          defaultOpen={defaultOpen}
          onOpenChange={(nextOpen) => onOpenChange?.(nextOpen)}
          showSwipeHandle
        >
          {children}
        </Drawer>
      ) : (
        <Dialog
          open={open}
          defaultOpen={defaultOpen}
          onOpenChange={(nextOpen) => onOpenChange?.(nextOpen)}
        >
          {children}
        </Dialog>
      )}
    </ResponsiveDialogContext.Provider>
  );
}

interface ResponsiveDialogTriggerProps {
  render?: React.ReactElement;
  className?: string;
  children?: React.ReactNode;
}

function ResponsiveDialogTrigger({
  render,
  className,
  children,
}: ResponsiveDialogTriggerProps) {
  const { isMobile } = useResponsiveDialog();

  if (isMobile) {
    return (
      <DrawerTrigger render={render} className={className}>
        {children}
      </DrawerTrigger>
    );
  }

  return (
    <DialogTrigger render={render} className={className}>
      {children}
    </DialogTrigger>
  );
}

interface ResponsiveDialogCloseProps {
  render?: React.ReactElement;
  className?: string;
  children?: React.ReactNode;
}

function ResponsiveDialogClose({
  render,
  className,
  children,
}: ResponsiveDialogCloseProps) {
  const { isMobile } = useResponsiveDialog();

  if (isMobile) {
    return (
      <DrawerClose render={render} className={className}>
        {children}
      </DrawerClose>
    );
  }

  return (
    <DialogClose render={render} className={className}>
      {children}
    </DialogClose>
  );
}

interface ResponsiveDialogContentProps {
  className?: string;
  drawerClassName?: string;
  showCloseButton?: boolean;
  children?: React.ReactNode;
}

function ResponsiveDialogContent({
  className,
  drawerClassName,
  showCloseButton = true,
  children,
}: ResponsiveDialogContentProps) {
  const { isMobile } = useResponsiveDialog();

  if (isMobile) {
    return (
      <DrawerContent className={cn("[--drawer-content-max-height:90dvh]", drawerClassName)}>
        {children}
      </DrawerContent>
    );
  }

  return (
    <DialogContent
      showCloseButton={showCloseButton}
      className={cn("flex max-h-[90dvh] flex-col overflow-hidden", className)}
    >
      {children}
    </DialogContent>
  );
}

function ResponsiveDialogHeader({ className, ...props }: React.ComponentProps<"div">) {
  const { isMobile } = useResponsiveDialog();

  if (isMobile) {
    return <DrawerHeader className={cn("text-left", className)} {...props} />;
  }

  return <DialogHeader className={cn("shrink-0", className)} {...props} />;
}

function ResponsiveDialogBody({ className, ...props }: React.ComponentProps<"div">) {
  const { isMobile } = useResponsiveDialog();

  if (isMobile) {
    return (
      <div
        data-slot="responsive-dialog-body"
        className={cn("min-h-0 flex-1 overflow-y-auto px-4 py-3", className)}
        {...props}
      />
    );
  }

  return (
    <div
      data-slot="responsive-dialog-body"
      className={cn("-mx-1 min-h-0 flex-1 overflow-y-auto px-1", className)}
      {...props}
    />
  );
}

function ResponsiveDialogFooter({ className, ...props }: React.ComponentProps<"div">) {
  const { isMobile } = useResponsiveDialog();

  if (isMobile) {
    return (
      <DrawerFooter
        className={cn(
          "border-t bg-muted/40 pt-3 pb-[max(1rem,env(safe-area-inset-bottom))]",
          className
        )}
        {...props}
      />
    );
  }

  return <DialogFooter className={cn("shrink-0", className)} {...props} />;
}

function ResponsiveDialogTitle({ className, ...props }: React.ComponentProps<"h2">) {
  const { isMobile } = useResponsiveDialog();

  if (isMobile) {
    return <DrawerTitle className={className} {...props} />;
  }

  return <DialogTitle className={className} {...props} />;
}

function ResponsiveDialogDescription({ className, ...props }: React.ComponentProps<"p">) {
  const { isMobile } = useResponsiveDialog();

  if (isMobile) {
    return <DrawerDescription className={className} {...props} />;
  }

  return <DialogDescription className={className} {...props} />;
}

export {
  ResponsiveDialog,
  ResponsiveDialogTrigger,
  ResponsiveDialogClose,
  ResponsiveDialogContent,
  ResponsiveDialogHeader,
  ResponsiveDialogBody,
  ResponsiveDialogFooter,
  ResponsiveDialogTitle,
  ResponsiveDialogDescription,
};
