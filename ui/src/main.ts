import { mount } from 'svelte';
import './app.css';
import './lib/theme/docfonts.css';
import App from './App.svelte';
import DemoApp from './demo/DemoApp.svelte';
import { look } from './lib/theme/look.svelte';

// 테마와 효과 단계: 주소(?theme= ?effects=)·빌드 때 환경(VITE_BITGEUL_THEME, 촬영용)이 저장해 둔 고름보다 앞선다(look.svelte.ts).
// 화면을 띄우기 전에 정해 다른 테마로 번쩍이지 않게 한다.
const params = new URLSearchParams(location.search);
look.start(params.get('theme') ?? import.meta.env.VITE_BITGEUL_THEME, params.get('effects'));

// ?demo=doc|tabs|empty|view 는 견본 화면(개발·촬영용). 없으면 실제 화면.
const app = mount(params.has('demo') ? DemoApp : App, { target: document.getElementById('app')! });

export default app;
