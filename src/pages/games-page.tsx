import { Gamepad2, Plus } from "lucide-react";

import { ProfileEditor } from "@/components/profile-editor";
import { Button } from "@/components/ui/button";
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty";
import { Skeleton } from "@/components/ui/skeleton";
import type { AppStatus, Display, GameProfile } from "@/lib/tauri";
import type { EditableDisplaySettings } from "@/lib/profile-math";

type GamesPageProps = {
  loading: boolean;
  profiles: GameProfile[];
  selectedProfile: GameProfile | null;
  selectedDraft: GameProfile | null;
  displays: Display[];
  status: AppStatus | null;
  onDiscover: () => void;
  onSave: (profile: GameProfile) => Promise<void>;
  onDraftChange: (profile: GameProfile) => void;
  onDelete: (profileId: string) => Promise<void>;
  onApply: (profileId: string) => Promise<void>;
  onTest: (profileId: string) => Promise<void>;
  onGamescopeLaunchOptions: (settings: EditableDisplaySettings) => Promise<string>;
  onLaunchSteamGame: (appId: number) => Promise<void>;
};

export function GamesPage({
  loading,
  profiles,
  selectedProfile,
  selectedDraft,
  displays,
  status,
  onDiscover,
  onSave,
  onDraftChange,
  onDelete,
  onApply,
  onTest,
  onGamescopeLaunchOptions,
  onLaunchSteamGame,
}: GamesPageProps) {
  if (loading) {
    return (
      <div className="page-loading" aria-label="Loading profiles">
        <Skeleton className="h-12 w-1/3" />
        <Skeleton className="h-5 w-1/2" />
        <Skeleton className="h-px w-full" />
        <Skeleton className="h-72 w-full" />
      </div>
    );
  }

  if (!status) {
    return (
      <Empty>
        <EmptyHeader>
          <EmptyMedia variant="icon"><Gamepad2 /></EmptyMedia>
          <EmptyTitle>Backend unavailable</EmptyTitle>
          <EmptyDescription>
            Review the load error above, then try loading GameResX again.
          </EmptyDescription>
        </EmptyHeader>
      </Empty>
    );
  }

  if (profiles.length === 0 || !selectedProfile || !selectedDraft) {
    return (
      <Empty>
        <EmptyHeader>
          <EmptyMedia variant="icon"><Gamepad2 /></EmptyMedia>
          <EmptyTitle>No profiles yet</EmptyTitle>
          <EmptyDescription>
            Discover an installed Steam game to create the first display profile.
          </EmptyDescription>
        </EmptyHeader>
        <EmptyContent>
          <Button onClick={onDiscover}>
            <Plus data-icon="inline-start" />
            Discover Steam games
          </Button>
        </EmptyContent>
      </Empty>
    );
  }

  return (
    <ProfileEditor
      key={selectedProfile.id}
      profile={selectedProfile}
      draft={selectedDraft}
      displays={displays}
      status={status}
      onSave={onSave}
      onDraftChange={onDraftChange}
      onDelete={onDelete}
      onApply={onApply}
      onTest={onTest}
      onGamescopeLaunchOptions={onGamescopeLaunchOptions}
      onLaunchSteamGame={onLaunchSteamGame}
    />
  );
}
