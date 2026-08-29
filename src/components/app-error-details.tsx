import type { AppError } from "@/lib/tauri";

type AppErrorDetailsProps = {
  error: AppError;
};

export function AppErrorDetails({ error }: AppErrorDetailsProps) {
  return (
    <div>
      <p>{error.message}</p>
      <p className="technical-details">
        {error.code}
        {error.platformCode === null ? "" : ` · platform ${error.platformCode}`}
      </p>
    </div>
  );
}
