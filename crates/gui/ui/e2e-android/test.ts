/** A phone and a daemon that other devices may reach. */
import { test as withDaemon } from '../e2e/daemon';
import { Phone } from './phone';

export const test = withDaemon.extend<{ phone: Phone }>({
  remote: true,
  // There is no browser on the computer in these tests, and so nothing it could complain about.
  complaints: async ({}, use) => {
    await use([]);
  },
  phone: async ({}, use, testInfo) => {
    const phone = await Phone.find();
    await use(phone);
    if (testInfo.status !== testInfo.expectedStatus) await phone.picture('failed');
    await phone.close();
  },
});
