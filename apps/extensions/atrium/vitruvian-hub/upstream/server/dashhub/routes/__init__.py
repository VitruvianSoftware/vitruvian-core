from . import editor, extensions, network, onboarding, preferences, vision, vision_profiles

TABLES = [part.routes for part in (preferences, extensions, network, onboarding, editor, vision, vision_profiles)]
