import type { ReactNode } from "react";

export const surface = "rounded-xl border border-line-hi bg-panel";
const buttonLayout = "inline-flex min-h-10 items-center justify-center rounded-md border px-3.5 text-sm font-medium transition-colors focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-silver disabled:opacity-50";
export const button = `${buttonLayout} border-line-hi text-paper hover:bg-raise`;
export const primary = `${buttonLayout} border-silver bg-silver text-ink hover:bg-silver-hi`;
export const input = "min-h-10 w-full min-w-0 rounded-md border border-line-hi bg-ink px-3 text-sm text-paper outline-none focus:border-silver [color-scheme:dark]";
export const main = "mx-auto w-full max-w-[88rem] px-4 pb-20 pt-24 sm:px-8 sm:pt-28 lg:px-12";

export function ErrorNotice({ message, retry }: { message: string; retry?: () => void }) {
  return <div className="flex flex-wrap items-center gap-3 rounded-lg border border-fault/35 px-4 py-3">
    <p className="text-sm text-fault" role="alert">{message}</p>
    {retry && <button type="button" className={button} onClick={retry}>Try again</button>}
  </div>;
}

export function Empty({ children }: { children: ReactNode }) {
  return <p className="rounded-xl border border-dashed border-line-hi p-6 text-sm text-mute">{children}</p>;
}
