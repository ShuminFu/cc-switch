import type { Story } from "@ladle/react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Switch } from "@/components/ui/switch";
import { Label } from "@/components/ui/label";
import { useTheme } from "@/components/theme-provider";

export default { title: "Theme" };

/** Light / dark / system plus the UX-10 high-contrast palette and accent. */
export const ThemeAndContrast: Story = () => {
  const { theme, setTheme, highContrast, setHighContrast, accent, setAccent } =
    useTheme();
  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center gap-2">
        {(["light", "dark", "system"] as const).map((mode) => (
          <Button
            key={mode}
            variant={theme === mode ? "default" : "outline"}
            onClick={() => setTheme(mode)}
          >
            {mode}
          </Button>
        ))}
        <div className="ml-4 flex items-center gap-2">
          <Switch
            id="story-high-contrast"
            checked={highContrast}
            onCheckedChange={setHighContrast}
          />
          <Label htmlFor="story-high-contrast">High contrast</Label>
        </div>
        <Button
          variant="ghost"
          onClick={() => setAccent(accent ? null : "#9333ea")}
        >
          {accent ? "Default accent" : "Purple accent"}
        </Button>
      </div>
      <Card className="max-w-md">
        <CardHeader>
          <CardTitle>Sample card</CardTitle>
        </CardHeader>
        <CardContent className="space-y-3">
          <p className="text-sm text-muted-foreground">
            Muted text must stay readable in high-contrast mode.
          </p>
          <div className="flex gap-2">
            <Button>Primary</Button>
            <Button variant="secondary">Secondary</Button>
            <Badge variant="outline">Badge</Badge>
          </div>
        </CardContent>
      </Card>
    </div>
  );
};
