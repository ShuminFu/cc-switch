import type { Story } from "@ladle/react";
import { useState } from "react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";

export default { title: "Primitives" };

const variants = [
  "default",
  "destructive",
  "outline",
  "secondary",
  "ghost",
  "link",
] as const;

export const Buttons: Story = () => (
  <div className="space-y-4">
    <div className="flex flex-wrap gap-2">
      {variants.map((variant) => (
        <Button key={variant} variant={variant}>
          {variant}
        </Button>
      ))}
    </div>
    <div className="flex flex-wrap items-center gap-2">
      <Button size="sm">Small</Button>
      <Button>Default</Button>
      <Button size="lg">Large</Button>
      <Button disabled>Disabled</Button>
    </div>
  </div>
);

export const Badges: Story = () => (
  <div className="flex gap-2">
    <Badge>default</Badge>
    <Badge variant="secondary">secondary</Badge>
    <Badge variant="destructive">destructive</Badge>
    <Badge variant="outline">outline</Badge>
  </div>
);

export const InputAndSwitch: Story = () => {
  const [on, setOn] = useState(true);
  return (
    <div className="max-w-sm space-y-4">
      <div className="space-y-1">
        <Label htmlFor="story-input">API key</Label>
        <Input id="story-input" placeholder="sk-…" />
      </div>
      <div className="flex items-center gap-2">
        <Switch id="story-switch" checked={on} onCheckedChange={setOn} />
        <Label htmlFor="story-switch">Enabled: {String(on)}</Label>
      </div>
    </div>
  );
};

export const TabsStory: Story = () => (
  <Tabs defaultValue="claude" className="max-w-md">
    <TabsList>
      <TabsTrigger value="claude">Claude</TabsTrigger>
      <TabsTrigger value="codex">Codex</TabsTrigger>
      <TabsTrigger value="gemini">Gemini</TabsTrigger>
    </TabsList>
    <TabsContent value="claude">Claude Code providers</TabsContent>
    <TabsContent value="codex">Codex providers</TabsContent>
    <TabsContent value="gemini">Gemini CLI providers</TabsContent>
  </Tabs>
);
TabsStory.storyName = "Tabs";
