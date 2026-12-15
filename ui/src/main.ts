import { mount } from 'svelte';
import './app.css';
import './lib/theme/docfonts.css';
import App from './App.svelte';
import DemoApp from './demo/DemoApp.svelte';
import { applyEffects, applyTheme, isEffects, isThemeKey } from './lib/theme/theme';

// 테마와 효과 단계는 주소(?theme= ?effects=) > 빌드 때 환경(VITE_BITGEUL_THEME, 촬영용) > 기본값(오로라, full) 순.
const params = new URLSearchParams(location.search);
const envTheme = import.meta.env.VITE_BITGEUL_THEME;
const t = params.get('theme') ?? envTheme;
const e = params.get('effects');
applyTheme(isThemeKey(t) ? t : 'aurora');
applyEffects(isEffects(e) ? e : 'full');

// ?demo=doc|tabs|empty|view 는 견본 화면(개발·촬영용). 없으면 실제 화면.
const app = mount(params.has('demo') ? DemoApp : App, { target: document.getElementById('app')! });

export default app;
