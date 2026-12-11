export class AuthSettings {
  appVerificationDisabledForTesting = false;
  forceRecaptchaFlowForTesting = false;
  private readonly smsCodes = new Map<string, string>();

  async setAutoRetrievedSmsCodeForPhoneNumber(phoneNumber: string, smsCode: string): Promise<null> {
    this.smsCodes.set(phoneNumber, smsCode);
    return null;
  }

  autoRetrievedSmsCode(phoneNumber: string): string | undefined {
    return this.smsCodes.get(phoneNumber);
  }
}
