import { useTranslation } from "react-i18next";
import { motion } from "framer-motion";
import { InstallCommandsCard } from "./about/InstallCommandsCard";
import { ToolVersionsCard } from "./about/ToolVersionsCard";
import { UpdateCard } from "./about/UpdateCard";

interface AboutSectionProps {
  isPortable: boolean;
}

/** Settings → About: app version and updates, local CLI tools (CCS-613). */
export function AboutSection({ isPortable }: AboutSectionProps) {
  const { t } = useTranslation();

  return (
    <motion.section
      initial={{ opacity: 0, y: 10 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.3 }}
      className="space-y-6"
    >
      <header className="space-y-1">
        <h3 className="text-sm font-medium">{t("common.about")}</h3>
        <p className="text-xs text-muted-foreground">
          {t("settings.aboutHint")}
        </p>
      </header>

      <UpdateCard isPortable={isPortable} />
      <ToolVersionsCard />
      <InstallCommandsCard />
    </motion.section>
  );
}
