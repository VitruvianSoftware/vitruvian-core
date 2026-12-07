from . import editor, extensions, network, onboarding, preferences

TABLES = [part.routes for part in (preferences, extensions, network, onboarding, editor)]
