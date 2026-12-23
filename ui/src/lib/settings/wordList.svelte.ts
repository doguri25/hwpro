// 낱말 목록(R3b): 설정의 "녹음 낱말" 구역과 녹음 패널의 "낱말 목록에 넣기"가 함께 쓰는 하나. 파일은 핵심부가 쥔다.
// 사람 이름일 수 있으므로 알림·콘솔·localStorage에 싣지 않는다.
import { backend as appBackend, BackendError, type AppBackend } from '../backend';

export type WordsBackend = Pick<AppBackend, 'recWords' | 'recWordsSet'>;
export type WordsSaved = 'ok' | 'limit' | 'failed';

export class WordList {
  /** 아직 읽지 않았으면 null. */
  words = $state.raw<readonly string[] | null>(null);
  /** 앞의 쓰기가 끝난 뒤에 다음 것을 쓴다(늦게 끝난 앞 쓰기가 덮지 않게). */
  private last: Promise<unknown> = Promise.resolve();

  constructor(private backend: WordsBackend) {}

  async load(): Promise<boolean> {
    try {
      await this.last;
      this.words = await this.backend.recWords();
      return true;
    } catch {
      return false;
    }
  }

  /** 목록을 통째로 바꾼다. */
  save(words: readonly string[]): Promise<WordsSaved> {
    const run = this.last.then(async (): Promise<WordsSaved> => {
      try {
        this.words = await this.backend.recWordsSet([...words]);
        return 'ok';
      } catch (e) {
        return e instanceof BackendError && e.code === 'BAD_ARGS' ? 'limit' : 'failed';
      }
    });
    this.last = run;
    return run;
  }

  /** 끝에 하나 더한다. 읽지 못했으면 있던 목록을 덮지 않게 쓰지 않는다. */
  async add(word: string): Promise<WordsSaved> {
    if (!(await this.load()) || !this.words) return 'failed';
    return this.words.includes(word) ? 'ok' : this.save([...this.words, word]);
  }
}

export const wordList = new WordList(appBackend);
